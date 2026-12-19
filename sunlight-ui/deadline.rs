//! Experimental receive side for a native diagnostic event loop. Requests
//! are synchronous: finish the caller's reply before another wait or render.
use sunlight_ipc::{
    ipc_recv_result, ipc_recv_until, EndpointId, IpcError, IpcMsg, IpcReceiveError,
};

#[derive(Debug)]
pub enum WaitError {
    Indefinite(IpcError),
    Scheduled(IpcReceiveError),
}

/// A wake may carry a request even at an expired deadline. Dispatch at most
/// one request, then check due work against syscall 194 before waiting again.
pub fn wait(endpoint: EndpointId, deadline: Option<u64>) -> Result<Option<IpcMsg>, WaitError> {
    match deadline {
        None => ipc_recv_result(endpoint)
            .map(Some)
            .map_err(WaitError::Indefinite),
        Some(t) => match ipc_recv_until(endpoint, t) {
            Ok(msg) => Ok(Some(msg)),
            Err(IpcReceiveError::Timeout | IpcReceiveError::Interrupted) => Ok(None),
            Err(error) => Err(WaitError::Scheduled(error)),
        },
    }
}
