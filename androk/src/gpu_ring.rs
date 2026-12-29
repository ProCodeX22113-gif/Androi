//! The fast way of a process's calls to the GPU's host: a ring of requests and one reply in memory both
//! map, in place of a sendmsg and a recvmsg each. The layout is iDroid's kernel/gpu_shm_rpc.h (GPL-3.0), version 1.
use std::sync::atomic::{AtomicU32, Ordering::*};
use std::time::{Duration, Instant};

const MAGIC: u32 = 0x4350_5247; // "GRPC"
const RING: usize = 256 * 1024;
const STRUCT_MAX: usize = 64 * 1024;
/// Offsets in ShmRpc: the client's words, the host's, the reply's, the ring and the reply.
const REQ_PROD: usize = 64;
const REQ_SEQ: usize = 68;
const CLOSED: usize = 72;
const SPACE_WAITING: usize = 76;
const HOST_WAKE: usize = 80;
const REQ_CONS: usize = 128;
const HOST_SLEEPING: usize = 132;
const REPLY_SEQ: usize = 192;
const CLIENT_SLEEPING: usize = 196;
const REQ_RING: usize = 4096;
const REPLY: usize = REQ_RING + RING;
const REPLY_STRUCT: usize = REPLY + super::REPLY;
/// sizeof(ShmRpc): its end rounded up to a page.
pub const SIZE: usize = (REPLY_STRUCT + STRUCT_MAX).next_multiple_of(4096);

/// The mapping and the connection it belongs to, which tells of the host's end.
pub struct Ring { at: usize, fd: i32 }

impl Ring {
    /// Maps the memory `memory` (closed here) that the host gave on `fd`, which is the ring's from here on.
    pub fn map(memory: i32, fd: i32) -> Option<Ring> {
        let p = unsafe { libc::mmap(std::ptr::null_mut(), SIZE, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_SHARED, memory, 0) };
        unsafe { libc::close(memory) };
        if p == libc::MAP_FAILED { unsafe { libc::close(fd) }; return None; }
        let r = Ring { at: p as usize, fd };
        ([0, 4, 8].map(|o| r.word(o).load(Relaxed)) == [MAGIC, 1, RING as u32]).then_some(r)
    }
    fn word(&self, o: usize) -> &AtomicU32 { unsafe { &*((self.at + o) as *const AtomicU32) } }
    fn put(&self, o: usize, b: &[u8]) { unsafe { std::ptr::copy_nonoverlapping(b.as_ptr(), (self.at + o) as *mut u8, b.len()) } }
    fn wake_host(&self) {
        self.word(HOST_WAKE).fetch_add(1, SeqCst);
        crate::shm::wake_all(self.word(HOST_WAKE));
    }
    /// The host ended the ring or itself.
    fn gone(&self) -> bool {
        if self.word(CLOSED).load(Acquire) != 0 { return true; }
        let mut p = libc::pollfd { fd: self.fd, events: libc::POLLIN | libc::POLLRDHUP, revents: 0 };
        (unsafe { libc::poll(&mut p, 1, 0) }) > 0 // the host sends nothing on it: any event is its end
    }
    /// Ends it for the host too; a fork's child only drops it, for it is still its parent's.
    pub fn close(self) {
        self.word(CLOSED).store(1, SeqCst);
        self.wake_host();
    }

    /// Puts a request into the ring; its number where a reply is wanted. None: the host is gone.
    pub fn send(&self, rq: &[u8], struct_in: &[u8], answered: bool) -> Option<u32> {
        let need = (8 + rq.len() + struct_in.len()).next_multiple_of(8);
        let prod = self.word(REQ_PROD).load(Relaxed);
        let mut pos = prod as usize % RING;
        let pad = if RING - pos < need { RING - pos } else { 0 };
        let total = (pad + need) as u32;
        let full = |cons: u32| RING as u32 - prod.wrapping_sub(cons) < total;
        while full(self.word(REQ_CONS).load(Acquire)) {
            if self.gone() { return None; }
            if self.word(HOST_SLEEPING).load(SeqCst) != 0 { self.wake_host(); }
            self.word(SPACE_WAITING).store(1, SeqCst);
            let cons = self.word(REQ_CONS).load(SeqCst);
            if full(cons) { crate::shm::wait(self.word(REQ_CONS), cons, Some(Duration::from_millis(10))); }
            self.word(SPACE_WAITING).store(0, Relaxed);
        }
        if self.word(CLOSED).load(Acquire) != 0 { return None; }
        if pad != 0 { self.put(REQ_RING + pos, &[0; 8]); pos = 0; }
        let mut seq = 0;
        if answered {
            seq = self.word(REQ_SEQ).load(Relaxed).wrapping_add(1).max(1);
            self.word(REQ_SEQ).store(seq, Relaxed);
        }
        let at = REQ_RING + pos;
        self.put(at, &(need as u32).to_le_bytes());
        self.put(at + 4, &seq.to_le_bytes());
        self.put(at + 8, rq);
        self.put(at + 8 + rq.len(), struct_in);
        self.word(REQ_PROD).store(prod.wrapping_add(total), SeqCst);
        if self.word(HOST_SLEEPING).load(SeqCst) != 0 { self.wake_host(); }
        Some(seq)
    }

    /// A request and its reply (gpu_link.h's Reply and the struct out after it). None: the host is gone.
    pub fn exchange(&self, rq: &[u8], struct_in: &[u8]) -> Option<Vec<u8>> {
        let seq = self.send(rq, struct_in, true)?;
        let word = self.word(REPLY_SEQ);
        // Most answers come sooner than a sleep and a wake take.
        if crate::shm::WATCHES.load(Relaxed) {
            let from = Instant::now();
            while word.load(Acquire) != seq && from.elapsed() < Duration::from_micros(30) {
                for _ in 0..32 { std::hint::spin_loop(); }
            }
        }
        while word.load(Acquire) != seq {
            if self.gone() && word.load(Acquire) != seq { return None; }
            let seen = word.load(Acquire);
            if seen == seq { break; }
            self.word(CLIENT_SLEEPING).store(1, SeqCst);
            if word.load(SeqCst) == seen { crate::shm::wait(word, seen, Some(Duration::from_millis(50))); }
            self.word(CLIENT_SLEEPING).store(0, Relaxed);
        }
        let from = |o: usize, n: usize| unsafe { std::slice::from_raw_parts((self.at + o) as *const u8, n) };
        let mut b = from(REPLY, super::REPLY).to_vec();
        let size = u32::from_le_bytes(b[8..12].try_into().unwrap()) as usize;
        if size > STRUCT_MAX { return None; }
        b.extend_from_slice(from(REPLY_STRUCT, size));
        Some(b)
    }
}

impl Drop for Ring {
    fn drop(&mut self) { unsafe { libc::munmap(self.at as _, SIZE); libc::close(self.fd); } }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A host as gpu-host's serve_shm_rpc: answers with the request's selector and its struct, until `closed`.
    fn host(r: &Ring) {
        let mut cons = 0u32;
        loop {
            let prod = r.word(REQ_PROD).load(Acquire);
            if prod == cons {
                if r.word(CLOSED).load(Acquire) != 0 { return; }
                let wake = r.word(HOST_WAKE).load(Acquire);
                r.word(HOST_SLEEPING).store(1, SeqCst);
                if r.word(REQ_PROD).load(SeqCst) == cons { crate::shm::wait(r.word(HOST_WAKE), wake, None); }
                r.word(HOST_SLEEPING).store(0, Relaxed);
                continue;
            }
            let at = r.at + REQ_RING + cons as usize % RING;
            let u = |o: usize| unsafe { *((at + o) as *const u32) };
            let (len, seq) = (u(0), u(4));
            let step = if len == 0 { RING as u32 - cons % RING as u32 } else { len };
            if len != 0 && seq != 0 {
                let n = u(8 + 36);
                let mut rp = vec![0u8; super::super::REPLY];
                rp[..4].copy_from_slice(&u(8 + 24).to_le_bytes());
                rp[8..12].copy_from_slice(&n.to_le_bytes());
                r.put(REPLY, &rp);
                r.put(REPLY_STRUCT, unsafe { std::slice::from_raw_parts((at + 8 + 176) as *const u8, n as usize) });
            }
            cons = cons.wrapping_add(step);
            r.word(REQ_CONS).store(cons, SeqCst);
            if r.word(SPACE_WAITING).load(SeqCst) != 0 { crate::shm::wake_all(r.word(REQ_CONS)); }
            if len != 0 && seq != 0 {
                r.word(REPLY_SEQ).store(seq, SeqCst);
                if r.word(CLIENT_SLEEPING).load(SeqCst) != 0 { crate::shm::wake_all(r.word(REPLY_SEQ)); }
            }
        }
    }

    #[test]
    fn every_call_gets_its_own_answer() {
        let memory = unsafe { libc::syscall(libc::SYS_memfd_create, c"ring".as_ptr(), 0) } as i32;
        assert_eq!(unsafe { libc::ftruncate(memory, SIZE as i64) }, 0);
        let mut pair = [0; 2];
        assert_eq!(unsafe { libc::socketpair(libc::AF_UNIX, libc::SOCK_SEQPACKET, 0, pair.as_mut_ptr()) }, 0);
        for (o, v) in [(0i64, MAGIC), (4, 1), (8, RING as u32)] { unsafe { libc::pwrite(memory, &v as *const u32 as _, 4, o) }; }
        let ours = Ring::map(unsafe { libc::dup(memory) }, pair[0]).unwrap();
        let theirs = Ring::map(memory, pair[1]).unwrap();
        let served = std::thread::spawn(move || { host(&theirs); theirs });
        for i in 0..3000u32 {
            let data = vec![i as u8; (i as usize * 37) % 60_000]; // the ring wraps many times
            let rq = super::super::request(4, 0, 0, i, 0, 0, data.len(), 0, &[]);
            if i % 3 == 0 { assert_eq!(ours.send(&rq, &data, false), Some(0)); continue; }
            let b = ours.exchange(&rq, &data).unwrap();
            assert_eq!((u32::from_le_bytes(b[..4].try_into().unwrap()), &b[super::super::REPLY..]), (i, &data[..]));
        }
        ours.word(CLOSED).store(1, SeqCst);
        ours.wake_host();
        drop(served.join().unwrap()); // the host's end of the socket goes with it
        assert!(ours.gone() && ours.exchange(&super::super::request(4, 0, 0, 1, 0, 0, 0, 0, &[]), &[]).is_none());
    }
}
