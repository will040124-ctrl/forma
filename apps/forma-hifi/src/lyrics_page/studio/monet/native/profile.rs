//! GPU timestamps for the opt-in native capture fixture. The preceding
//! readback has already completed by the time we poll, so there is no spin.
use std::cell::RefCell;
use windows::Win32::Graphics::Direct3D11::*;

struct Timer {
    range: ID3D11Query,
    start: ID3D11Query,
    end: ID3D11Query,
    elapsed: Vec<f64>,
    active: bool,
}

thread_local! {
    static TIMER: RefCell<Option<Timer>> = const { RefCell::new(None) };
}

impl Timer {
    fn new(device: &ID3D11Device) -> Self {
        let query = |kind| {
            let mut handle = None;
            let desc = D3D11_QUERY_DESC {
                Query: kind,
                MiscFlags: 0,
            };
            unsafe { device.CreateQuery(&desc, Some(&mut handle)).unwrap() };
            handle.unwrap()
        };
        Self {
            range: query(D3D11_QUERY_TIMESTAMP_DISJOINT),
            start: query(D3D11_QUERY_TIMESTAMP),
            end: query(D3D11_QUERY_TIMESTAMP),
            elapsed: Vec::new(),
            active: false,
        }
    }

    fn collect(&mut self, context: &ID3D11DeviceContext) {
        let mut range = D3D11_QUERY_DATA_TIMESTAMP_DISJOINT::default();
        let (mut a, mut b) = (0u64, 0u64);
        unsafe {
            context
                .GetData(
                    &self.range,
                    Some(std::ptr::from_mut(&mut range).cast()),
                    size_of_val(&range) as u32,
                    0,
                )
                .unwrap();
            context
                .GetData(&self.start, Some(std::ptr::from_mut(&mut a).cast()), 8, 0)
                .unwrap();
            context
                .GetData(&self.end, Some(std::ptr::from_mut(&mut b).cast()), 8, 0)
                .unwrap();
        }
        if !range.Disjoint.as_bool() && range.Frequency > 0 && b > a && a != 0 {
            self.elapsed
                .push((b - a) as f64 * 1000. / range.Frequency as f64);
        }
    }
}

pub(in crate::lyrics_page::studio) fn begin(device: &ID3D11Device, ctx: &ID3D11DeviceContext) {
    if std::env::var_os("FORMA_PV_PROFILE").is_none() {
        return;
    }
    TIMER.with_borrow_mut(|slot| {
        let timer = slot.get_or_insert_with(|| Timer::new(device));
        if timer.active {
            timer.collect(ctx);
        }
        unsafe {
            ctx.Begin(&timer.range);
            ctx.End(&timer.start);
        }
        timer.active = true;
    });
}

pub(in crate::lyrics_page::studio) fn end(ctx: &ID3D11DeviceContext) {
    TIMER.with_borrow(|slot| {
        if let Some(timer) = slot {
            unsafe {
                ctx.End(&timer.end);
                ctx.End(&timer.range);
            }
        }
    });
}

pub(in crate::lyrics_page::studio) fn finish() -> Vec<f64> {
    TIMER.take().map(|t| t.elapsed).unwrap_or_default()
}
