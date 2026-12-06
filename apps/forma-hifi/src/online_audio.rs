//! Adapts Folia's progressive cache reader to the Forma decoder.

use std::io::{self, Read, Seek, SeekFrom};
use std::sync::Arc;
use std::sync::atomic::Ordering;

use folia_core::{AudioInput, DownloadReader};
use forma_audio::{MediaSource, StreamInput, StreamReadState, StreamSourceFactory};

pub(crate) fn stream_input(input: AudioInput) -> StreamInput {
    let open_source = input.download
        .filter(|download| !(download.progress().1 && input.path.is_file()))
        .map(|download| -> StreamSourceFactory {
            Box::new(move |state| Box::new(BufferedInput {
                reader: download.reader_with_status(state.cancelled.clone(), state.waiting.clone()),
                state,
            }))
        });
    StreamInput { path: input.path, open_source }
}

struct BufferedInput {
    reader: DownloadReader,
    state: Arc<StreamReadState>,
}

impl Read for BufferedInput {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.reader.read(buffer)
    }
}

impl Seek for BufferedInput {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        self.reader.seek(from)
    }
}

impl MediaSource for BufferedInput {
    fn is_seekable(&self) -> bool {
        !self.state.linear_seek.load(Ordering::Acquire) || self.reader.random_access()
    }

    fn byte_len(&self) -> Option<u64> {
        if self.state.probing.load(Ordering::Acquire) { self.reader.byte_len() } else { self.reader.content_len() }
    }
}
