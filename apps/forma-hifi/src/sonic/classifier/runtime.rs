//! One WinML session per classification worker. No model file or audio leaves memory.

#[cfg(windows)]
use windows::{
    AI::MachineLearning::{
        LearningModel, LearningModelBinding, LearningModelDevice, LearningModelDeviceKind,
        LearningModelSession, LearningModelSessionOptions, TensorFloat,
    },
    Storage::Streams::{DataWriter, InMemoryRandomAccessStream, RandomAccessStreamReference},
    Win32::System::WinRT::{
        ML::{ILearningModelSessionOptionsNative, ILearningModelSessionOptionsNative1},
        RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize,
    },
    core::{HSTRING, Interface},
};

// RoUninitialize must run on the initializing thread, even if setup fails partway.
#[cfg(windows)]
struct Apartment(std::marker::PhantomData<std::rc::Rc<()>>);

#[cfg(windows)]
impl Apartment {
    fn enter() -> Option<Self> {
        // SAFETY: Both S_OK and S_FALSE create exactly one obligation to uninitialize.
        unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.ok()?;
        Some(Self(std::marker::PhantomData))
    }
}

#[cfg(windows)]
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: The guard cannot move across threads and only exists after success.
        unsafe { RoUninitialize() };
    }
}

#[cfg(windows)]
pub(super) struct Session {
    binding: LearningModelBinding,
    session: LearningModelSession,
    input: HSTRING,
    output: HSTRING,
    // Fields drop in declaration order. Release all WinRT handles first.
    _apartment: Apartment,
}

#[cfg(windows)]
fn load_model() -> Option<LearningModel> {
    const MODEL: &[u8] = include_bytes!("../../../resources/models/msd-vgg.onnx");
    let size = u32::try_from(MODEL.len()).ok()?;
    if size == 0 {
        return None;
    }
    let stream = InMemoryRandomAccessStream::new().ok()?;
    {
        let writer = DataWriter::new().ok()?;
        writer.WriteBytes(MODEL).ok()?;
        let bytes = writer.DetachBuffer().ok()?;
        if stream.WriteAsync(&bytes).ok()?.join().ok()? != size
            || !stream.FlushAsync().ok()?.join().ok()?
        {
            return None;
        }
    }
    stream.Seek(0).ok()?;
    let source = RandomAccessStreamReference::CreateFromStream(&stream).ok()?;
    LearningModel::LoadFromStream(&source).ok()
}

#[cfg(windows)]
fn cpu_options() -> Option<LearningModelSessionOptions> {
    let options = LearningModelSessionOptions::new().ok()?;
    // Do not fall back to WinML's default pool of all logical processors.
    let native = options.cast::<ILearningModelSessionOptionsNative>().ok()?;
    let threads = if let Ok(spin) = options.cast::<ILearningModelSessionOptionsNative1>() {
        // SAFETY: Both interfaces are obtained from the live options object via QI.
        unsafe { spin.SetIntraOpThreadSpinning(0) }.ok()?;
        if std::thread::available_parallelism().is_ok_and(|n| n.get() >= 4) {
            2
        } else {
            1
        }
    } else {
        // Older versions lack the spinning switch. Use only the calling thread.
        1
    };
    // SAFETY: A positive thread count is set before session creation.
    unsafe { native.SetIntraOpNumThreadsOverride(threads) }.ok()?;
    options.SetCloseModelOnSessionCreation(true).ok()?;
    Some(options)
}

#[cfg(windows)]
impl Session {
    pub(super) fn new() -> Option<Self> {
        let apartment = Apartment::enter()?;
        let options = cpu_options()?;
        let device = LearningModelDevice::Create(LearningModelDeviceKind::Cpu).ok()?;
        let model = load_model()?;
        let session = LearningModelSession::CreateFromModelOnDeviceWithSessionOptions(
            &model, &device, &options,
        )
        .ok()?;
        let binding = LearningModelBinding::CreateFromSession(&session).ok()?;
        Some(Self {
            binding,
            session,
            input: HSTRING::from("mel"),
            output: HSTRING::from("scores"),
            _apartment: apartment,
        })
    }

    pub(super) fn predict(&self, mel: &[f32]) -> Option<[f32; 50]> {
        if mel.len() != 187 * 96 || !mel.iter().all(|v| v.is_finite()) {
            return None;
        }
        let input = TensorFloat::CreateFromShapeArrayAndDataArray(&[1, 1, 187, 96], mel).ok()?;
        self.binding.Clear().ok()?;
        self.binding.Bind(&self.input, &input).ok()?;
        let result = self.session.Evaluate(&self.binding, &HSTRING::new()).ok()?;
        if !result.Succeeded().ok()? {
            return None;
        }
        let output = result
            .Outputs()
            .ok()?
            .Lookup(&self.output)
            .ok()?
            .cast::<TensorFloat>()
            .ok()?;
        let shape = output.Shape().ok()?;
        if shape.Size().ok()? != 2 || shape.GetAt(0).ok()? != 1 || shape.GetAt(1).ok()? != 50 {
            return None;
        }
        let values = output.GetAsVectorView().ok()?;
        let mut scores = [0.0; 50];
        if values.Size().ok()? != 50 || values.GetMany(0, &mut scores).ok()? != 50 {
            return None;
        }
        scores
            .iter()
            .all(|v| (0.0..=1.0).contains(v))
            .then_some(scores)
    }
}

#[cfg(windows)]
impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.binding.Clear();
        let _ = self.session.Close();
    }
}

#[cfg(not(windows))]
pub(super) struct Session;

#[cfg(not(windows))]
impl Session {
    pub(super) fn new() -> Option<Self> {
        None
    }

    pub(super) fn predict(&self, _mel: &[f32]) -> Option<[f32; 50]> {
        None
    }
}
