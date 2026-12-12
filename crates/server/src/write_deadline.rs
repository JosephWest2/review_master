//! Time only writes blocked on the peer. A pending handler or a quiet event
//! stream can go much longer than this without having any bytes to send.
use std::{
    io,
    os::fd::AsRawFd,
    pin::Pin,
    task::{Context, Poll},
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncWrite, ReadBuf},
    time::{Sleep, sleep},
};

pub(super) struct WriteDeadline<T> {
    inner: T,
    idle: Duration,
    queued: fn(&T) -> Option<i32>,
    blocked: Option<(Pin<Box<Sleep>>, Option<i32>)>,
}

impl<T> WriteDeadline<T> {
    pub(super) fn new(inner: T) -> Self {
        Self {
            inner,
            queued: |_| None,
            idle: Duration::from_secs(5),
            blocked: None,
        }
    }
}

impl<T: AsyncRead + Unpin> AsyncRead for WriteDeadline<T> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_read(cx, buf)
    }
}

impl<T: AsyncWrite + Unpin> AsyncWrite for WriteDeadline<T> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        let result = Pin::new(&mut self.inner).poll_write(cx, buf);
        self.progress(cx, result)
    }

    fn is_write_vectored(&self) -> bool {
        self.inner.is_write_vectored()
    }

    fn poll_write_vectored(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bufs: &[io::IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        let result = Pin::new(&mut self.inner).poll_write_vectored(cx, bufs);
        self.progress(cx, result)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

// A large TCP send buffer can drain for seconds before the socket is
// writable again. Compare its depth only while a write is pending.
impl WriteDeadline<tokio::net::TcpStream> {
    pub(super) fn tcp(inner: tokio::net::TcpStream) -> Self {
        Self {
            queued: queue_depth,
            // A browser can consume megabyte-sized chunks from its internal
            // queue between TCP reads, even while JavaScript reads steadily.
            idle: Duration::from_secs(30),
            ..Self::new(inner)
        }
    }
}

fn queue_depth(socket: &tokio::net::TcpStream) -> Option<i32> {
    let fd = socket.as_raw_fd();
    let mut bytes: libc::c_int = 0;
    // SAFETY: the socket stays open and each call writes one integer.
    #[cfg(target_os = "linux")]
    let result = unsafe { libc::ioctl(fd, libc::TIOCOUTQ, &mut bytes) };
    #[cfg(target_os = "macos")]
    let result = unsafe {
        let mut len = size_of_val(&bytes) as libc::socklen_t;
        libc::getsockopt(
            fd,
            libc::SOL_SOCKET,
            libc::SO_NWRITE,
            (&raw mut bytes).cast(),
            &mut len,
        )
    };
    (result == 0).then_some(bytes)
}

impl<T> WriteDeadline<T> {
    fn progress(
        &mut self,
        cx: &mut Context<'_>,
        result: Poll<io::Result<usize>>,
    ) -> Poll<io::Result<usize>> {
        if result.is_ready() {
            if matches!(result,Poll::Ready(Ok(n)) if n>0) {
                self.blocked = None;
            }
            return result;
        }
        loop {
            let (timer, previous) = self
                .blocked
                .get_or_insert_with(|| (Box::pin(sleep(self.idle)), (self.queued)(&self.inner)));
            std::task::ready!(timer.as_mut().poll(cx));
            let current = (self.queued)(&self.inner);
            if previous.zip(current).is_none_or(|(a, b)| b >= a) {
                return Poll::Ready(Err(io::ErrorKind::TimedOut.into()));
            }
            self.blocked = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncWriteExt, duplex};
    use tokio::time::Instant;

    #[tokio::test(start_paused = true)]
    async fn blocked_vectored_write_survives_progress_but_not_a_stall() {
        let (socket, _peer) = duplex(16);
        let start = Instant::now();
        let mut out = WriteDeadline::new((socket, start));
        out.queued = |(_, start)| {
            100_i32
                .saturating_sub(start.elapsed().as_secs() as i32 * 10)
                .max(0)
                .into()
        };
        // Check the same deadline logic used by both write paths while
        // simulating a queue that drains for 10 seconds without a wakeup.
        let err = std::future::poll_fn(|cx| out.progress(cx, Poll::Pending))
            .await
            .unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::TimedOut);
        assert_eq!(start.elapsed().as_secs(), 15);

        let (socket, _peer) = duplex(16);
        let mut writer = WriteDeadline::new(socket);
        assert!(writer.is_write_vectored());
        let bufs = [io::IoSlice::new(b"12345678"), io::IoSlice::new(b"12345678")];
        assert_eq!(writer.write_vectored(&bufs).await.unwrap(), 16);
        assert_eq!(
            writer.write_vectored(&bufs).await.unwrap_err().kind(),
            io::ErrorKind::TimedOut
        );
    }
}
