#![no_std]

extern crate alloc;
#[cfg(test)]
extern crate std;

use alloc::borrow::Cow;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

pub const HISTORY_LIMIT: usize = 32;
/// Maximum number of independently owned authenticated sessions clipd tracks.
pub const MAX_SESSIONS: usize = 8;
/// Per-session bound on retained items (current + history). Keeps worst-case
/// storage bounded independently of the legacy global history limit.
pub const SESSION_HISTORY_LIMIT: usize = 4;
pub const MAX_TEXT_BYTES: usize = 2048;
pub const MAX_FILE_LIST_BYTES: usize = 2048;
pub const MAX_BINARY_BYTES: usize = 1024;
pub const MAX_SUMMARY_BYTES: usize = 64;
pub const WIRE_MAGIC_ITEM: u32 = 0x434C_4950;
pub const WIRE_MAGIC_SET: u32 = 0x4353_4554;
pub const WIRE_MAGIC_LIST: u32 = 0x434C_5354;
pub const WIRE_MAGIC_HISTORY: u32 = 0x4348_4953;
pub const WIRE_MAGIC_CURRENT: u32 = 0x4343_5552;
pub const WIRE_VERSION: u16 = 1;

pub const KV_KEY_CURRENT: &str = "clip/curr";
pub const KV_KEY_HISTORY: &str = "clip/hist";

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipboardKind {
    Text = 1,
    FileList = 2,
    Binary = 3,
}

impl ClipboardKind {
    pub const fn from_u8(value: u8) -> Option<Self> {
        match value {
            1 => Some(Self::Text),
            2 => Some(Self::FileList),
            3 => Some(Self::Binary),
            _ => None,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::FileList => "files",
            Self::Binary => "binary",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClipboardItem {
    pub id: u32,
    pub kind: ClipboardKind,
    pub mime: String,
    pub created_at_ms: u64,
    pub payload: Vec<u8>,
    pub source_app: Option<String>,
}

impl ClipboardItem {
    pub fn size(&self) -> u32 {
        self.payload.len() as u32
    }

    pub fn summary(&self) -> String {
        match self.kind {
            ClipboardKind::Text => text_preview(bytes_to_lossy(&self.payload).as_ref()),
            ClipboardKind::FileList => summarize_file_list(&self.payload),
            ClipboardKind::Binary => format!("{} bytes ({})", self.payload.len(), self.mime),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClipboardSummary {
    pub id: u32,
    pub kind: ClipboardKind,
    pub mime: String,
    pub created_at_ms: u64,
    pub summary: String,
    pub size: u32,
    pub is_current: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClipboardSetRequest {
    pub kind: ClipboardKind,
    pub mime: String,
    pub payload: Vec<u8>,
    pub source_app: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClipboardState {
    history: Vec<ClipboardItem>,
    current_id: Option<u32>,
    next_id: u32,
    history_limit: usize,
}

impl ClipboardState {
    pub fn new() -> Self {
        Self {
            history: Vec::new(),
            current_id: None,
            next_id: 1,
            history_limit: HISTORY_LIMIT,
        }
    }

    /// A clipboard state bounded to `limit` retained items. Used for
    /// per-session storage so the global footprint stays predictable.
    pub fn with_limit(limit: usize) -> Self {
        Self {
            history: Vec::new(),
            current_id: None,
            next_id: 1,
            history_limit: limit.clamp(1, HISTORY_LIMIT),
        }
    }

    pub fn from_persisted(
        current_id: Option<u32>,
        next_id: u32,
        history: Vec<ClipboardItem>,
    ) -> Self {
        let mut state = Self {
            history,
            current_id,
            next_id: if next_id == 0 { 1 } else { next_id },
            history_limit: HISTORY_LIMIT,
        };
        state.compact();
        state
    }

    pub fn current(&self) -> Option<&ClipboardItem> {
        let current_id = self.current_id?;
        self.history.iter().find(|item| item.id == current_id)
    }

    pub fn history(&self) -> &[ClipboardItem] {
        &self.history
    }

    /// Optional compare-and-set guard; zero keeps existing unconditional clients compatible.
    pub fn matches_expected_current(&self, expected: u64) -> bool {
        expected == 0 || self.current_id.map(u64::from) == Some(expected)
    }

    pub fn current_id(&self) -> Option<u32> {
        self.current_id
    }

    pub fn next_id(&self) -> u32 {
        self.next_id
    }

    pub fn summaries(&self) -> Vec<ClipboardSummary> {
        self.history
            .iter()
            .map(|item| ClipboardSummary {
                id: item.id,
                kind: item.kind,
                mime: item.mime.clone(),
                created_at_ms: item.created_at_ms,
                summary: item.summary(),
                size: item.size(),
                is_current: self.current_id == Some(item.id),
            })
            .collect()
    }

    pub fn set_item(
        &mut self,
        request: ClipboardSetRequest,
        created_at_ms: u64,
    ) -> Result<SetOutcome, ClipError> {
        validate_request(&request)?;

        if let Some(current_id) = self.current().and_then(|current| {
            (current.kind == request.kind
                && current.mime == request.mime
                && current.payload == request.payload)
                .then_some(current.id)
        }) {
            self.move_to_front_by_id(current_id);
            self.current_id = Some(current_id);
            return Ok(SetOutcome {
                current_id,
                evicted_ids: Vec::new(),
            });
        }

        let id = self.alloc_id();
        self.history.insert(
            0,
            ClipboardItem {
                id,
                kind: request.kind,
                mime: request.mime,
                created_at_ms,
                payload: request.payload,
                source_app: request.source_app,
            },
        );
        self.current_id = Some(id);
        let evicted_ids = self.trim_history();
        Ok(SetOutcome {
            current_id: id,
            evicted_ids,
        })
    }

    pub fn select_by_index(&mut self, index: usize) -> Result<u32, ClipError> {
        if index >= self.history.len() {
            return Err(ClipError::NotFound);
        }
        let id = self.history[index].id;
        self.move_to_front_by_id(id);
        self.current_id = Some(id);
        Ok(id)
    }

    pub fn select_by_id(&mut self, id: u32) -> Result<u32, ClipError> {
        self.select_listed_item(id, None)
    }

    pub fn select_listed_item(
        &mut self,
        id: u32,
        created_at_ms: Option<u64>,
    ) -> Result<u32, ClipError> {
        if self.history.iter().any(|item| {
            item.id == id && created_at_ms.is_none_or(|created| created == item.created_at_ms)
        }) {
            self.move_to_front_by_id(id);
            self.current_id = Some(id);
            Ok(id)
        } else {
            Err(ClipError::NotFound)
        }
    }

    pub fn clear_current(&mut self) {
        self.current_id = None;
    }

    pub fn clear_history(&mut self) -> Vec<u32> {
        let ids = self.history.iter().map(|item| item.id).collect();
        self.history.clear();
        self.current_id = None;
        ids
    }

    fn alloc_id(&mut self) -> u32 {
        let id = if self.next_id == 0 { 1 } else { self.next_id };
        self.next_id = id.wrapping_add(1);
        if self.next_id == 0 {
            self.next_id = 1;
        }
        id
    }

    fn move_to_front_by_id(&mut self, id: u32) {
        if let Some(pos) = self.history.iter().position(|item| item.id == id) {
            if pos != 0 {
                let item = self.history.remove(pos);
                self.history.insert(0, item);
            }
        }
    }

    fn trim_history(&mut self) -> Vec<u32> {
        let mut evicted = Vec::new();
        while self.history.len() > self.history_limit {
            if let Some(item) = self.history.pop() {
                evicted.push(item.id);
            }
        }
        evicted
    }

    fn compact(&mut self) {
        let mut unique = Vec::new();
        for item in self.history.drain(..) {
            if unique
                .iter()
                .any(|existing: &ClipboardItem| existing.id == item.id)
            {
                continue;
            }
            unique.push(item);
            if unique.len() >= self.history_limit {
                break;
            }
        }
        self.history = unique;
        if self.current_id.is_some() && self.current().is_none() {
            self.current_id = None;
        }
    }
}

pub struct SetOutcome {
    pub current_id: u32,
    pub evicted_ids: Vec<u32>,
}

/// Upper bound on callers whose most recent reply-page view clipd still owns.
/// One session can contain several processes, each an independent caller, so
/// this is deliberately larger than [`MAX_SESSIONS`].
pub const MAX_TRACKED_REPLIES: usize = 32;

/// Tracks clipd's own view of each caller's most recent byte reply.
///
/// `shm_alloc` maps the reply page in clipd as well as handing the token to the
/// caller; the caller frees its own view after mapping. Clipd must release its
/// view too, or one page leaks per byte reply. Releasing a caller's previous
/// view when that same caller issues its next request is safe because
/// `ipc_call` is synchronous: the caller has already mapped and freed (or
/// abandoned) the earlier page before sending the next message.
///
/// The type is pure bookkeeping; the caller supplies how to release a token so
/// it can be unit-tested without a kernel.
pub struct ReplyLedger {
    entries: [Option<(u64, sunlight_ipc::CapabilityToken)>; MAX_TRACKED_REPLIES],
}

impl ReplyLedger {
    pub const fn new() -> Self {
        Self {
            entries: [None; MAX_TRACKED_REPLIES],
        }
    }

    pub fn tracked(&self) -> usize {
        self.entries.iter().filter(|slot| slot.is_some()).count()
    }

    /// Remove and return the tracked reply token for `pid`, if any.
    pub fn take(&mut self, pid: u64) -> Option<sunlight_ipc::CapabilityToken> {
        for slot in self.entries.iter_mut() {
            if matches!(slot, Some((owner, _)) if *owner == pid) {
                return slot.take().map(|(_, token)| token);
            }
        }
        None
    }

    /// Record the newest reply token for `pid`, returning any token it replaces.
    pub fn record(
        &mut self,
        pid: u64,
        token: sunlight_ipc::CapabilityToken,
    ) -> Option<sunlight_ipc::CapabilityToken> {
        if let Some(slot) = self
            .entries
            .iter_mut()
            .find(|slot| matches!(slot, Some((owner, _)) if *owner == pid))
        {
            let previous = slot.take().map(|(_, token)| token);
            *slot = Some((pid, token));
            return previous;
        }
        if let Some(slot) = self.entries.iter_mut().find(|slot| slot.is_none()) {
            *slot = Some((pid, token));
            return None;
        }
        // Table full: reclaim the oldest entry defensively. The bound is far
        // above the number of live clipboard clients, so this is not expected
        // in practice; the displaced caller has almost certainly consumed its
        // page by now.
        let displaced = self.entries[0].take().map(|(_, token)| token);
        self.entries[0] = Some((pid, token));
        displaced
    }

    /// Drop and release every tracked reply whose caller `alive` rejects.
    /// Returns the number of entries drained.
    pub fn drain_dead(
        &mut self,
        mut alive: impl FnMut(u64) -> bool,
        mut release: impl FnMut(sunlight_ipc::CapabilityToken),
    ) -> usize {
        let mut drained = 0;
        for slot in self.entries.iter_mut() {
            if let Some((pid, _)) = *slot {
                if !alive(pid) {
                    if let Some((_, token)) = slot.take() {
                        release(token);
                    }
                    drained += 1;
                }
            }
        }
        drained
    }
}

/// Trusted account-session identity. `id`/`epoch` come from the kernel's
/// process table via the clipboard credential syscall; they are never taken
/// from a caller-supplied request field. Same-UID sessions differ by `id`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SessionKey {
    pub id: u64,
    pub epoch: u64,
}

impl SessionKey {
    /// Reject the zero sentinel the kernel uses for "no live session".
    pub const fn new(id: u64, epoch: u64) -> Option<Self> {
        if id == 0 || epoch == 0 {
            None
        } else {
            Some(Self { id, epoch })
        }
    }
}

struct SessionClipboard {
    key: SessionKey,
    state: ClipboardState,
}

/// Independently owned clipboard state per authenticated session, bounded in
/// both session count and per-session item count.
pub struct SessionTable {
    sessions: Vec<SessionClipboard>,
}

impl SessionTable {
    pub const fn new() -> Self {
        Self {
            sessions: Vec::new(),
        }
    }

    pub fn session_count(&self) -> usize {
        self.sessions.len()
    }

    pub fn total_items(&self) -> usize {
        self.sessions
            .iter()
            .map(|session| session.state.history().len())
            .sum()
    }

    pub fn keys(&self) -> impl Iterator<Item = SessionKey> + '_ {
        self.sessions.iter().map(|session| session.key)
    }

    pub fn get(&self, key: SessionKey) -> Option<&ClipboardState> {
        self.sessions
            .iter()
            .find(|session| session.key == key)
            .map(|session| &session.state)
    }

    pub fn get_mut(&mut self, key: SessionKey) -> Option<&mut ClipboardState> {
        self.sessions
            .iter_mut()
            .find(|session| session.key == key)
            .map(|session| &mut session.state)
    }

    /// Return the state for `key`, creating an empty bounded state on first
    /// use. Fails closed with `Exhausted` when the session table is full.
    pub fn ensure(&mut self, key: SessionKey) -> Result<&mut ClipboardState, ClipError> {
        if let Some(index) = self
            .sessions
            .iter()
            .position(|session| session.key == key)
        {
            return Ok(&mut self.sessions[index].state);
        }
        if self.sessions.len() >= MAX_SESSIONS {
            return Err(ClipError::Exhausted);
        }
        self.sessions
            .try_reserve(1)
            .map_err(|_| ClipError::Exhausted)?;
        self.sessions.push(SessionClipboard {
            key,
            state: ClipboardState::with_limit(SESSION_HISTORY_LIMIT),
        });
        Ok(&mut self
            .sessions
            .last_mut()
            .expect("just pushed")
            .state)
    }

    /// Drop one session's state. Returns true when the session was present.
    pub fn remove(&mut self, key: SessionKey) -> bool {
        if let Some(index) = self
            .sessions
            .iter()
            .position(|session| session.key == key)
        {
            self.sessions.remove(index);
            true
        } else {
            false
        }
    }

    /// Retain only sessions for which `live` returns true. Returns the number
    /// of reclaimed sessions.
    pub fn retain_live(&mut self, mut live: impl FnMut(SessionKey) -> bool) -> usize {
        let before = self.sessions.len();
        self.sessions.retain(|session| live(session.key));
        before - self.sessions.len()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipError {
    BadRequest,
    NotFound,
    TooLarge,
    Unsupported,
    Corrupt,
    Internal,
    /// The caller has no live authenticated session authorized for clipboard use.
    Unauthorized,
    /// The per-session or global clipboard storage bound is exhausted.
    Exhausted,
}

impl ClipError {
    pub const fn code(self) -> u64 {
        match self {
            Self::BadRequest => sunlight_ipc::ClipMsg::ERR_BAD_REQUEST,
            Self::NotFound => sunlight_ipc::ClipMsg::ERR_NOT_FOUND,
            Self::TooLarge => sunlight_ipc::ClipMsg::ERR_TOO_LARGE,
            Self::Unsupported => sunlight_ipc::ClipMsg::ERR_UNSUPPORTED,
            Self::Corrupt => sunlight_ipc::ClipMsg::ERR_CORRUPT,
            Self::Internal => sunlight_ipc::ClipMsg::ERR_INTERNAL,
            Self::Unauthorized => sunlight_ipc::ClipMsg::ERR_UNAUTHORIZED,
            Self::Exhausted => sunlight_ipc::ClipMsg::ERR_LIMIT,
        }
    }
}

pub fn item_key(id: u32) -> String {
    format!("clip/i/{:08x}", id)
}

pub fn encode_current(current_id: Option<u32>) -> Vec<u8> {
    let mut out = Vec::new();
    push_u32(&mut out, WIRE_MAGIC_CURRENT);
    push_u16(&mut out, WIRE_VERSION);
    push_u16(&mut out, 0);
    push_u32(&mut out, current_id.unwrap_or(0));
    out
}

pub fn decode_current(bytes: &[u8]) -> Result<Option<u32>, ClipError> {
    let mut index = 0usize;
    if take_u32(bytes, &mut index) != Some(WIRE_MAGIC_CURRENT) {
        return Err(ClipError::Corrupt);
    }
    if take_u16(bytes, &mut index) != Some(WIRE_VERSION) {
        return Err(ClipError::Corrupt);
    }
    let _ = take_u16(bytes, &mut index).ok_or(ClipError::Corrupt)?;
    let current = take_u32(bytes, &mut index).ok_or(ClipError::Corrupt)?;
    if current == 0 {
        Ok(None)
    } else {
        Ok(Some(current))
    }
}

pub fn encode_history_state(next_id: u32, ids: &[u32]) -> Vec<u8> {
    let mut out = Vec::new();
    push_u32(&mut out, WIRE_MAGIC_HISTORY);
    push_u16(&mut out, WIRE_VERSION);
    push_u16(&mut out, ids.len() as u16);
    push_u32(&mut out, next_id);
    for id in ids {
        push_u32(&mut out, *id);
    }
    out
}

pub fn decode_history_state(bytes: &[u8]) -> Result<(u32, Vec<u32>), ClipError> {
    let mut index = 0usize;
    if take_u32(bytes, &mut index) != Some(WIRE_MAGIC_HISTORY) {
        return Err(ClipError::Corrupt);
    }
    if take_u16(bytes, &mut index) != Some(WIRE_VERSION) {
        return Err(ClipError::Corrupt);
    }
    let count = take_u16(bytes, &mut index).ok_or(ClipError::Corrupt)? as usize;
    if count > HISTORY_LIMIT {
        return Err(ClipError::Corrupt);
    }
    let next_id = take_u32(bytes, &mut index).ok_or(ClipError::Corrupt)?;
    let mut ids = Vec::with_capacity(count);
    for _ in 0..count {
        ids.push(take_u32(bytes, &mut index).ok_or(ClipError::Corrupt)?);
    }
    Ok((if next_id == 0 { 1 } else { next_id }, ids))
}

pub fn encode_item(item: &ClipboardItem) -> Vec<u8> {
    let mut out = Vec::new();
    let flags = if item.source_app.is_some() { 1u8 } else { 0u8 };
    let source = item.source_app.as_deref().unwrap_or("");
    push_u32(&mut out, WIRE_MAGIC_ITEM);
    push_u16(&mut out, WIRE_VERSION);
    out.push(item.kind as u8);
    out.push(flags);
    push_u32(&mut out, item.id);
    push_u64(&mut out, item.created_at_ms);
    push_u32(&mut out, item.payload.len() as u32);
    push_u16(&mut out, item.mime.len() as u16);
    push_u16(&mut out, source.len() as u16);
    out.extend_from_slice(item.mime.as_bytes());
    out.extend_from_slice(source.as_bytes());
    out.extend_from_slice(&item.payload);
    out
}

pub fn decode_item(bytes: &[u8]) -> Result<ClipboardItem, ClipError> {
    let mut index = 0usize;
    if take_u32(bytes, &mut index) != Some(WIRE_MAGIC_ITEM) {
        return Err(ClipError::Corrupt);
    }
    if take_u16(bytes, &mut index) != Some(WIRE_VERSION) {
        return Err(ClipError::Corrupt);
    }
    let kind = ClipboardKind::from_u8(take_u8(bytes, &mut index).ok_or(ClipError::Corrupt)?)
        .ok_or(ClipError::Corrupt)?;
    let flags = take_u8(bytes, &mut index).ok_or(ClipError::Corrupt)?;
    let id = take_u32(bytes, &mut index).ok_or(ClipError::Corrupt)?;
    let created_at_ms = take_u64(bytes, &mut index).ok_or(ClipError::Corrupt)?;
    let payload_len = take_u32(bytes, &mut index).ok_or(ClipError::Corrupt)? as usize;
    let mime_len = take_u16(bytes, &mut index).ok_or(ClipError::Corrupt)? as usize;
    let source_len = take_u16(bytes, &mut index).ok_or(ClipError::Corrupt)? as usize;
    let mime = take_string(bytes, &mut index, mime_len)?;
    let source_app = if (flags & 1) != 0 && source_len > 0 {
        Some(take_string(bytes, &mut index, source_len)?)
    } else {
        let _ = take_vec(bytes, &mut index, source_len)?;
        None
    };
    let payload = take_vec(bytes, &mut index, payload_len)?;
    Ok(ClipboardItem {
        id,
        kind,
        mime,
        created_at_ms,
        payload,
        source_app,
    })
}

pub fn encode_set_request(request: &ClipboardSetRequest) -> Vec<u8> {
    let mut out = Vec::new();
    let flags = if request.source_app.is_some() {
        1u8
    } else {
        0u8
    };
    let source = request.source_app.as_deref().unwrap_or("");
    push_u32(&mut out, WIRE_MAGIC_SET);
    push_u16(&mut out, WIRE_VERSION);
    out.push(request.kind as u8);
    out.push(flags);
    push_u16(&mut out, request.mime.len() as u16);
    push_u16(&mut out, source.len() as u16);
    push_u32(&mut out, request.payload.len() as u32);
    out.extend_from_slice(request.mime.as_bytes());
    out.extend_from_slice(source.as_bytes());
    out.extend_from_slice(&request.payload);
    out
}

pub fn decode_set_request(bytes: &[u8]) -> Result<ClipboardSetRequest, ClipError> {
    let mut index = 0usize;
    if take_u32(bytes, &mut index) != Some(WIRE_MAGIC_SET) {
        return Err(ClipError::Corrupt);
    }
    if take_u16(bytes, &mut index) != Some(WIRE_VERSION) {
        return Err(ClipError::Corrupt);
    }
    let kind = ClipboardKind::from_u8(take_u8(bytes, &mut index).ok_or(ClipError::Corrupt)?)
        .ok_or(ClipError::Corrupt)?;
    let flags = take_u8(bytes, &mut index).ok_or(ClipError::Corrupt)?;
    let mime_len = take_u16(bytes, &mut index).ok_or(ClipError::Corrupt)? as usize;
    let source_len = take_u16(bytes, &mut index).ok_or(ClipError::Corrupt)? as usize;
    let payload_len = take_u32(bytes, &mut index).ok_or(ClipError::Corrupt)? as usize;
    let mime = take_string(bytes, &mut index, mime_len)?;
    let source_app = if (flags & 1) != 0 && source_len > 0 {
        Some(take_string(bytes, &mut index, source_len)?)
    } else {
        let _ = take_vec(bytes, &mut index, source_len)?;
        None
    };
    let payload = take_vec(bytes, &mut index, payload_len)?;
    Ok(ClipboardSetRequest {
        kind,
        mime,
        payload,
        source_app,
    })
}

pub fn encode_summary_list(list: &[ClipboardSummary]) -> Vec<u8> {
    let mut out = Vec::new();
    push_u32(&mut out, WIRE_MAGIC_LIST);
    push_u16(&mut out, WIRE_VERSION);
    push_u16(&mut out, list.len() as u16);
    for item in list {
        push_u32(&mut out, item.id);
        out.push(item.kind as u8);
        out.push(if item.is_current { 1 } else { 0 });
        push_u16(&mut out, item.mime.len() as u16);
        push_u16(&mut out, item.summary.len() as u16);
        push_u32(&mut out, item.size);
        push_u64(&mut out, item.created_at_ms);
        out.extend_from_slice(item.mime.as_bytes());
        out.extend_from_slice(item.summary.as_bytes());
    }
    out
}

pub fn decode_summary_list(bytes: &[u8]) -> Result<Vec<ClipboardSummary>, ClipError> {
    let mut index = 0usize;
    if take_u32(bytes, &mut index) != Some(WIRE_MAGIC_LIST) {
        return Err(ClipError::Corrupt);
    }
    if take_u16(bytes, &mut index) != Some(WIRE_VERSION) {
        return Err(ClipError::Corrupt);
    }
    let count = take_u16(bytes, &mut index).ok_or(ClipError::Corrupt)? as usize;
    if count > HISTORY_LIMIT {
        return Err(ClipError::Corrupt);
    }
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let id = take_u32(bytes, &mut index).ok_or(ClipError::Corrupt)?;
        let kind = ClipboardKind::from_u8(take_u8(bytes, &mut index).ok_or(ClipError::Corrupt)?)
            .ok_or(ClipError::Corrupt)?;
        let current = take_u8(bytes, &mut index).ok_or(ClipError::Corrupt)? == 1;
        let mime_len = take_u16(bytes, &mut index).ok_or(ClipError::Corrupt)? as usize;
        let summary_len = take_u16(bytes, &mut index).ok_or(ClipError::Corrupt)? as usize;
        let size = take_u32(bytes, &mut index).ok_or(ClipError::Corrupt)?;
        let created_at_ms = take_u64(bytes, &mut index).ok_or(ClipError::Corrupt)?;
        let mime = take_string(bytes, &mut index, mime_len)?;
        let summary = take_string(bytes, &mut index, summary_len)?;
        out.push(ClipboardSummary {
            id,
            kind,
            mime,
            created_at_ms,
            summary,
            size,
            is_current: current,
        });
    }
    Ok(out)
}

pub fn encode_file_list(paths: &[&str]) -> Vec<u8> {
    let mut out = Vec::new();
    for (index, path) in paths.iter().enumerate() {
        if index > 0 {
            out.push(0);
        }
        out.extend_from_slice(path.as_bytes());
    }
    out
}

pub fn decode_file_list(bytes: &[u8]) -> Result<Vec<String>, ClipError> {
    let text = core::str::from_utf8(bytes).map_err(|_| ClipError::Corrupt)?;
    Ok(text
        .split('\0')
        .filter(|part| !part.is_empty())
        .map(ToString::to_string)
        .collect())
}

pub fn summarize_file_list(bytes: &[u8]) -> String {
    match decode_file_list(bytes) {
        Ok(paths) if paths.is_empty() => "(no paths)".to_string(),
        Ok(paths) => {
            let first = sanitize_summary(&paths[0]);
            if paths.len() == 1 {
                first
            } else {
                format!("{} (+{} more)", first, paths.len() - 1)
            }
        }
        Err(_) => "(invalid file list)".to_string(),
    }
}

pub fn bytes_to_lossy(bytes: &[u8]) -> Cow<'_, str> {
    match core::str::from_utf8(bytes) {
        Ok(text) => Cow::Borrowed(text),
        Err(_) => String::from_utf8_lossy(bytes),
    }
}

fn text_preview(text: &str) -> String {
    use unicode_segmentation::UnicodeSegmentation;

    let mut preview = String::new();
    let mut ellipsis_boundary = 0;
    for cluster in text.graphemes(true) {
        let cluster = match cluster {
            "\r\n" | "\r" | "\n" => "\n",
            cluster if cluster.chars().all(char::is_control) => " ",
            cluster => cluster,
        };
        if preview.len() + cluster.len() > MAX_SUMMARY_BYTES {
            preview.truncate(ellipsis_boundary);
            preview.push('…');
            return preview;
        }
        preview.push_str(cluster);
        if preview.len() + '…'.len_utf8() <= MAX_SUMMARY_BYTES {
            ellipsis_boundary = preview.len();
        }
    }
    if preview.trim().is_empty() {
        return "(empty)".to_string();
    }
    preview
}

pub fn sanitize_summary(text: &str) -> String {
    let mut out = String::new();
    let mut truncated = false;
    for ch in text.chars() {
        let ch = if ch.is_control() { ' ' } else { ch };
        if out.len() + ch.len_utf8() > MAX_SUMMARY_BYTES {
            truncated = true;
            break;
        }
        out.push(ch);
    }
    out.truncate(out.trim_end().len());
    if out.trim_start().is_empty() {
        return "(empty)".to_string();
    }
    let mut summary = out.trim_start().to_string();
    if truncated {
        while summary.len() + '…'.len_utf8() > MAX_SUMMARY_BYTES {
            summary.pop();
        }
        summary.push('…');
    }
    summary
}

fn validate_request(request: &ClipboardSetRequest) -> Result<(), ClipError> {
    if request.mime.is_empty() {
        return Err(ClipError::BadRequest);
    }
    match request.kind {
        ClipboardKind::Text => {
            if request.mime != "text/plain" {
                return Err(ClipError::BadRequest);
            }
            if request.payload.len() > MAX_TEXT_BYTES {
                return Err(ClipError::TooLarge);
            }
            if core::str::from_utf8(&request.payload).is_err() {
                return Err(ClipError::BadRequest);
            }
        }
        ClipboardKind::FileList => {
            if request.mime != "x-sunlight/file-list"
                && request.mime != "x-sunlight/file-list;operation=cut"
            {
                return Err(ClipError::BadRequest);
            }
            if request.payload.len() > MAX_FILE_LIST_BYTES {
                return Err(ClipError::TooLarge);
            }
            if decode_file_list(&request.payload)?.is_empty() {
                return Err(ClipError::BadRequest);
            }
        }
        ClipboardKind::Binary => {
            if request.payload.len() > MAX_BINARY_BYTES {
                return Err(ClipError::TooLarge);
            }
            return Err(ClipError::Unsupported);
        }
    }
    Ok(())
}

fn push_u16(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn push_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn push_u64(out: &mut Vec<u8>, value: u64) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn take_u8(bytes: &[u8], index: &mut usize) -> Option<u8> {
    let value = *bytes.get(*index)?;
    *index += 1;
    Some(value)
}

fn take_u16(bytes: &[u8], index: &mut usize) -> Option<u16> {
    if *index + 2 > bytes.len() {
        return None;
    }
    let mut raw = [0u8; 2];
    raw.copy_from_slice(&bytes[*index..*index + 2]);
    *index += 2;
    Some(u16::from_le_bytes(raw))
}

fn take_u32(bytes: &[u8], index: &mut usize) -> Option<u32> {
    if *index + 4 > bytes.len() {
        return None;
    }
    let mut raw = [0u8; 4];
    raw.copy_from_slice(&bytes[*index..*index + 4]);
    *index += 4;
    Some(u32::from_le_bytes(raw))
}

fn take_u64(bytes: &[u8], index: &mut usize) -> Option<u64> {
    if *index + 8 > bytes.len() {
        return None;
    }
    let mut raw = [0u8; 8];
    raw.copy_from_slice(&bytes[*index..*index + 8]);
    *index += 8;
    Some(u64::from_le_bytes(raw))
}

fn take_string(bytes: &[u8], index: &mut usize, len: usize) -> Result<String, ClipError> {
    String::from_utf8(take_vec(bytes, index, len)?).map_err(|_| ClipError::Corrupt)
}

fn take_vec(bytes: &[u8], index: &mut usize, len: usize) -> Result<Vec<u8>, ClipError> {
    if *index + len > bytes.len() {
        return Err(ClipError::Corrupt);
    }
    let out = bytes[*index..*index + len].to_vec();
    *index += len;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use alloc::string::ToString;

    use super::{
        decode_item, decode_set_request, encode_file_list, encode_item, encode_set_request,
        validate_request, ClipError, ClipboardKind, ClipboardSetRequest, ClipboardState,
    };

    #[test]
    fn text_preview_preserves_line_breaks_and_whole_graphemes() {
        assert_eq!(
            super::text_preview("سلام e\u{301}\r\nالعَرَبِيَّة"),
            "سلام e\u{301}\nالعَرَبِيَّة"
        );
        let prefix = "a".repeat(super::MAX_SUMMARY_BYTES - 4);
        let text = alloc::format!("{prefix}e\u{301}xyz");
        assert_eq!(super::text_preview(&text), alloc::format!("{prefix}…"));

        let text = alloc::format!("{prefix}👩\u{200d}💻 tail");
        assert_eq!(super::text_preview(&text), alloc::format!("{prefix}…"));

        let exact = alloc::format!("{}e\u{301}", "a".repeat(super::MAX_SUMMARY_BYTES - 3));
        assert_eq!(super::text_preview(&exact), exact);
    }

    #[test]
    fn truncated_preview_round_trip_keeps_the_listed_item_and_all_bytes() {
        let text = alloc::format!("فارسی e\u{301}\r\n{}", "العربية ".repeat(120));
        let mut state = ClipboardState::new();
        let first = state.set_item(text_request(&text), 10).unwrap().current_id;
        let listed = state.summaries().remove(0);
        assert!(listed.summary.ends_with('…'));
        assert!(listed.summary.len() <= super::MAX_SUMMARY_BYTES);
        assert_eq!(listed.size as usize, text.len());

        state.set_item(text_request("replacement"), 20).unwrap();
        let summaries = super::encode_summary_list(&state.summaries());
        let refreshed = super::decode_summary_list(&summaries).unwrap();
        let refreshed = refreshed.iter().find(|item| item.id == first).unwrap();
        assert_eq!(refreshed.created_at_ms, listed.created_at_ms);
        assert_eq!(refreshed.summary, listed.summary);
        assert_eq!(
            state.select_listed_item(first, Some(listed.created_at_ms)),
            Ok(first)
        );
        assert_eq!(state.current().unwrap().payload, text.as_bytes());
    }

    #[test]
    fn cut_file_list_round_trips_and_remains_distinct_from_copy() {
        let mut state = ClipboardState::new();
        let mut request = ClipboardSetRequest {
            kind: ClipboardKind::FileList,
            mime: "x-sunlight/file-list;operation=cut".to_string(),
            source_app: Some("sunlight-files".to_string()),
            payload: encode_file_list(&["/home/a", "/home/folder"]),
        };
        state
            .set_item(
                decode_set_request(&encode_set_request(&request)).unwrap(),
                1,
            )
            .unwrap();
        let cut = state.current().unwrap().clone();
        let decoded = decode_item(&encode_item(&cut)).unwrap();
        assert_eq!(decoded.mime, request.mime);
        assert_eq!(decoded.payload, request.payload);
        assert!(state.matches_expected_current(cut.id as u64));
        request.mime = "x-sunlight/file-list".to_string();
        state.set_item(request, 2).unwrap();
        assert_ne!(state.current_id(), Some(cut.id));
        assert!(!state.matches_expected_current(cut.id as u64));
        assert!(state.matches_expected_current(0));
        state.clear_current();
        assert!(!state.matches_expected_current(cut.id as u64));
    }

    #[test]
    fn accepts_plain_text_mime() {
        let request = ClipboardSetRequest {
            kind: ClipboardKind::Text,
            mime: "text/plain".to_string(),
            payload: b"hello".to_vec(),
            source_app: Some("test".to_string()),
        };
        assert_eq!(validate_request(&request), Ok(()));
    }

    #[test]
    fn rejects_text_plain_with_charset_suffix() {
        let request = ClipboardSetRequest {
            kind: ClipboardKind::Text,
            mime: "text/plain;charset=utf-8".to_string(),
            payload: b"hello".to_vec(),
            source_app: Some("test".to_string()),
        };
        assert_eq!(validate_request(&request), Err(ClipError::BadRequest));
    }

    #[test]
    fn rejects_text_payload_above_bound() {
        let request = ClipboardSetRequest {
            kind: ClipboardKind::Text,
            mime: "text/plain".to_string(),
            payload: alloc::vec![b'a'; super::MAX_TEXT_BYTES + 1],
            source_app: Some("test".to_string()),
        };
        assert_eq!(validate_request(&request), Err(ClipError::TooLarge));
        let at_limit = ClipboardSetRequest {
            payload: alloc::vec![b'a'; super::MAX_TEXT_BYTES],
            ..request
        };
        assert_eq!(validate_request(&at_limit), Ok(()));
    }

    fn text_request(text: &str) -> ClipboardSetRequest {
        ClipboardSetRequest {
            kind: ClipboardKind::Text,
            mime: "text/plain".to_string(),
            payload: text.as_bytes().to_vec(),
            source_app: Some("test".to_string()),
        }
    }

    #[test]
    fn history_restores_exact_text_and_rejects_stale_references() {
        let mut state = super::ClipboardState::with_limit(2);
        let text = "Latin فارسی العربية Cafe\u{301}\nsecond line";
        let first = state.set_item(text_request(text), 10).unwrap().current_id;
        let second = state.set_item(text_request("replacement"), 20).unwrap().current_id;

        assert_eq!(
            state.select_listed_item(first, Some(11)),
            Err(ClipError::NotFound)
        );
        assert_eq!(state.current_id(), Some(second));
        assert_eq!(state.select_listed_item(first, Some(10)), Ok(first));
        assert_eq!(state.current().unwrap().payload, text.as_bytes());

        state.set_item(text_request("third"), 30).unwrap();
        assert_eq!(
            state.select_listed_item(second, Some(20)),
            Err(ClipError::NotFound)
        );
        state.clear_history();
        assert_eq!(
            state.select_listed_item(first, Some(10)),
            Err(ClipError::NotFound)
        );
    }

    #[test]
    fn history_selection_resolves_colliding_ids_within_the_session() {
        let session_a = super::SessionKey::new(1, 1).unwrap();
        let session_b = super::SessionKey::new(2, 1).unwrap();
        let mut table = super::SessionTable::new();
        let a = table.ensure(session_a).unwrap();
        let a_id = a.set_item(text_request("session A"), 10).unwrap().current_id;
        let b = table.ensure(session_b).unwrap();
        let b_id = b.set_item(text_request("session B"), 20).unwrap().current_id;

        assert_eq!(a_id, b_id);
        assert_eq!(
            b.select_listed_item(a_id, Some(10)),
            Err(ClipError::NotFound)
        );
        assert_eq!(b.select_by_id(a_id), Ok(b_id));
        assert_eq!(b.current().unwrap().payload, b"session B");
        assert_eq!(
            table.get(session_a).unwrap().current().unwrap().payload,
            b"session A"
        );
    }

    #[test]
    fn same_uid_sessions_are_independent() {
        let mut table = super::SessionTable::new();
        let a = super::SessionKey::new(7, 1).unwrap();
        let b = super::SessionKey::new(8, 1).unwrap();
        table.ensure(a).unwrap().set_item(text_request("alpha"), 1).unwrap();
        table.ensure(b).unwrap().set_item(text_request("beta"), 2).unwrap();
        assert_eq!(table.get(a).unwrap().current().unwrap().payload, b"alpha");
        assert_eq!(table.get(b).unwrap().current().unwrap().payload, b"beta");
    }

    #[test]
    fn missing_session_has_no_content() {
        let mut table = super::SessionTable::new();
        let a = super::SessionKey::new(7, 1).unwrap();
        let other = super::SessionKey::new(9, 1).unwrap();
        table.ensure(a).unwrap().set_item(text_request("alpha"), 1).unwrap();
        assert!(table.get(other).is_none());
    }

    #[test]
    fn session_key_rejects_zero_sentinel() {
        assert!(super::SessionKey::new(0, 1).is_none());
        assert!(super::SessionKey::new(1, 0).is_none());
        assert!(super::SessionKey::new(1, 1).is_some());
    }

    #[test]
    fn session_table_is_bounded_and_reclaims_terminated_sessions() {
        let mut table = super::SessionTable::new();
        for id in 1..=super::MAX_SESSIONS as u64 {
            table.ensure(super::SessionKey::new(id, 1).unwrap()).unwrap();
        }
        assert_eq!(
            table.ensure(super::SessionKey::new(999, 1).unwrap()).err(),
            Some(ClipError::Exhausted)
        );
        let reclaimed = table.retain_live(|key| key.id != 3);
        assert_eq!(reclaimed, 1);
        assert!(table.get(super::SessionKey::new(3, 1).unwrap()).is_none());
        assert!(table
            .ensure(super::SessionKey::new(999, 1).unwrap())
            .is_ok());
    }

    #[test]
    fn per_session_history_is_bounded() {
        let mut table = super::SessionTable::new();
        let a = super::SessionKey::new(7, 1).unwrap();
        {
            let state = table.ensure(a).unwrap();
            for index in 0..(super::SESSION_HISTORY_LIMIT + 3) {
                state
                    .set_item(text_request(&alloc::format!("item-{index}")), index as u64)
                    .unwrap();
            }
            assert!(state.history().len() <= super::SESSION_HISTORY_LIMIT);
        }
        assert!(table.total_items() <= super::SESSION_HISTORY_LIMIT);
    }

    #[test]
    fn reply_ledger_take_returns_and_clears_the_callers_token() {
        let mut ledger = super::ReplyLedger::new();
        let token = sunlight_ipc::CapabilityToken(0x11);
        assert_eq!(ledger.record(41, token), None);
        assert_eq!(ledger.tracked(), 1);
        assert_eq!(ledger.take(41), Some(token));
        assert_eq!(ledger.tracked(), 0);
        assert_eq!(ledger.take(41), None);
    }

    #[test]
    fn reply_ledger_record_replaces_the_same_callers_token() {
        let mut ledger = super::ReplyLedger::new();
        let first = sunlight_ipc::CapabilityToken(0x21);
        let second = sunlight_ipc::CapabilityToken(0x22);
        assert_eq!(ledger.record(41, first), None);
        assert_eq!(ledger.record(41, second), Some(first));
        assert_eq!(ledger.tracked(), 1);
        assert_eq!(ledger.take(41), Some(second));
    }

    #[test]
    fn reply_ledger_drains_only_dead_callers() {
        let mut ledger = super::ReplyLedger::new();
        let live = sunlight_ipc::CapabilityToken(0x31);
        let dead = sunlight_ipc::CapabilityToken(0x32);
        ledger.record(7, live);
        ledger.record(8, dead);
        let mut released = alloc::vec::Vec::new();
        let drained = ledger.drain_dead(
            |pid| pid == 7,
            |token| released.push(token),
        );
        assert_eq!(drained, 1);
        assert_eq!(released, alloc::vec![dead]);
        assert_eq!(ledger.take(7), Some(live));
        assert_eq!(ledger.take(8), None);
    }

    #[test]
    fn reply_ledger_is_bounded_and_displaces_oldest() {
        let mut ledger = super::ReplyLedger::new();
        for index in 0..super::MAX_TRACKED_REPLIES {
            assert_eq!(
                ledger.record(index as u64, sunlight_ipc::CapabilityToken(index as u64 + 1)),
                None
            );
        }
        assert_eq!(ledger.tracked(), super::MAX_TRACKED_REPLIES);
        let displaced = ledger.record(
            super::MAX_TRACKED_REPLIES as u64,
            sunlight_ipc::CapabilityToken(0x99),
        );
        assert_eq!(displaced, Some(sunlight_ipc::CapabilityToken(1)));
        assert_eq!(ledger.tracked(), super::MAX_TRACKED_REPLIES);
    }

    /// A GET reply is encoded from a snapshot before the reply is delivered, so
    /// a replacement SET handled later cannot mutate bytes already in flight.
    #[test]
    fn encoded_reply_snapshot_survives_later_replacement() {
        let mut table = super::SessionTable::new();
        let a = super::SessionKey::new(7, 1).unwrap();
        let state = table.ensure(a).unwrap();
        state.set_item(text_request("first"), 1).unwrap();
        let snapshot = encode_item(state.current().unwrap());
        state.set_item(text_request("second"), 2).unwrap();
        assert_eq!(decode_item(&snapshot).unwrap().payload, b"first");
        assert_eq!(table.get(a).unwrap().current().unwrap().payload, b"second");
    }

    /// A revoked session's state is dropped before the next request can read
    /// it, and the freed slot is reusable by a later session.
    #[test]
    fn revoked_session_is_unobservable_and_slot_is_reused() {
        let mut table = super::SessionTable::new();
        let a = super::SessionKey::new(7, 1).unwrap();
        table.ensure(a).unwrap().set_item(text_request("secret"), 1).unwrap();
        assert_eq!(table.retain_live(|key| key != a), 1);
        assert!(table.get(a).is_none());
        let b = super::SessionKey::new(8, 1).unwrap();
        table.ensure(b).unwrap().set_item(text_request("fresh"), 2).unwrap();
        assert_eq!(table.get(b).unwrap().current().unwrap().payload, b"fresh");
    }

    /// A SET copies the caller's request bytes out before replying, so the
    /// caller terminating (or reusing its page) after the copy cannot corrupt
    /// the stored item.
    #[test]
    fn set_request_bytes_are_copied_out_of_the_caller_page() {
        let mut wire = encode_set_request(&text_request("alpha"));
        let request = decode_set_request(&wire).unwrap();
        wire.fill(0);
        assert_eq!(request.payload, b"alpha");
    }
}
