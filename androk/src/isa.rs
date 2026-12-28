//! Instructions that iOS runs without asking first, as every iPhone it is for has them, done here when the phone's CPU raises
//! SIGILL for them: FJCVTZS (JavaScript's numbers), LDAPR, LDAPUR and STLUR, pointer authentication in code made at run time,
//! FlagM, DIT, SB, FRINTTS, SHA3 and SHA512, and the counters. The idea and the list are iDroid's (kernel/isa_compat.cpp, GPL-3.0).

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::*};

const N: u64 = 1 << 31;
const Z: u64 = 1 << 30;
const C: u64 = 1 << 29;
const V: u64 = 1 << 28;

/// What an instruction works on: the general registers with sp as the 32nd, the flags, and the vector registers.
pub struct Cpu<'a> { pub x: &'a mut [u64; 31], pub sp: &'a mut u64, pub pc: &'a mut u64, pub pstate: &'a mut u64, pub fp: Option<&'a mut Fp> }

/// The kernel's fpsimd_context, its head too: the registers begin at 16.
#[repr(C)]
pub struct Fp { pub head: [u32; 2], pub fpsr: u32, pub fpcr: u32, pub v: [u128; 32] }

impl Cpu<'_> {
    fn get(&self, r: u32) -> u64 { if r == 31 { 0 } else { self.x[r as usize] } }
    fn set(&mut self, r: u32, v: u64) { if r != 31 { self.x[r as usize] = v; } }
    fn base(&self, r: u32) -> u64 { if r == 31 { *self.sp } else { self.x[r as usize] } }
    fn flags(&mut self, f: u64) { *self.pstate = *self.pstate & !(N | Z | C | V) | f; }
}

/// The faulting instruction of guest code, if it is one of these. False: a crash, as before.
pub fn on_sigill(ctx: *mut libc::ucontext_t) -> bool {
    let m = unsafe { &mut (*ctx).uc_mcontext };
    if !crate::run::vm::inside(m.pc, 4) { return false; }
    let w = unsafe { *(m.pc as *const u32) };
    let pc = m.pc;
    // The records of the signal frame: the magic number and the size of each, then its content.
    let mut at = (m as *mut _ as u64 + 288) as *mut u32;
    let end = (at as u64 + 4096) as *mut u32;
    let mut fp = None;
    while at < end {
        let (magic, size) = unsafe { (*at, *at.add(1)) };
        if magic == 0x4650_8001 { fp = Some(unsafe { &mut *(at as *mut Fp) }); break; }
        if magic == 0 || size < 8 { break; }
        at = unsafe { at.add(size as usize / 4) };
    }
    let regs: &mut [u64; 31] = unsafe { &mut *(std::ptr::addr_of_mut!(m.regs) as *mut [u64; 31]) };
    let mut cpu = Cpu { x: regs, sp: &mut m.sp, pc: &mut m.pc, pstate: &mut m.pstate, fp };
    if !emulate(&mut cpu, w) { return false; }
    // A word that has a plain form is written over, so that it traps once: code made at run time returns through such words.
    if let Some(plain) = crate::rewrite::pac_word(w).filter(|_| !crate::rewrite::pac()) { put(pc, w, plain); }
    tell(w, pc);
    true
}

/// The first of each kind goes to the log.
fn tell(w: u32, pc: u64) {
    static TOLD: AtomicU32 = AtomicU32::new(0);
    let kind = match w >> 24 { 0x1E => 0, 0x38 | 0x78 | 0xB8 => 1, 0x19 | 0x59 | 0x99 | 0xD9 => 2, 0xCE => 3, 0xD5 => 4, 0xBA | 0x3A => 5, _ => 6 };
    if TOLD.fetch_or(1 << kind, Relaxed) & 1 << kind == 0 { crate::run::log(&format!("androk: this CPU lacks {w:#010x} at {pc:#x}: done in software")); }
}

/// Writes one instruction into guest code whatever its page allows, if `old` is still there.
fn put(pc: u64, old: u32, new: u32) {
    // Where the kernel refuses this, the word goes on trapping.
    unsafe {
        let fd = libc::open(c"/proc/self/mem".as_ptr(), libc::O_RDWR | libc::O_CLOEXEC);
        if fd >= 0 {
            if *(pc as *const u32) == old && libc::pwrite(fd, &new as *const u32 as _, 4, pc as _) == 4 { crate::run::clear_cache(pc, 4); }
            libc::close(fd);
        }
    }
}

/// Does `w` on these registers and goes past it; false when it is none of these.
pub fn emulate(c: &mut Cpu, w: u32) -> bool {
    let (rd, rn) = (w & 31, w >> 5 & 31);
    let done = if w & 0xFFFF_FC00 == 0x1E7E_0000 { jscvt(c, rd, rn) }
        else if w & 0xFFBE_7C00 == 0x1E28_4000 { frintts(c, w) }
        else if w & 0x3FFF_FC00 == 0x38BF_C000 { load(c, w >> 30, 1, c.base(rn), rd) }
        else if w & 0x3F20_0C00 == 0x1900_0000 {
            let at = c.base(rn).wrapping_add(((w << 11) as i32 >> 23) as i64 as u64);
            match (w >> 22 & 3, w >> 30) {
                (2, 3) | (3, 2 | 3) => false,
                (0, size) => store(size, at, c.get(rd)),
                (kind, size) => load(c, size, kind, at, rd),
            }
        }
        else if w & 0xFF00_0000 == 0xCE00_0000 { sha(c, w) }
        else { system(c, w) };
    if done { *c.pc += 4; return true; }
    // Pointer authentication: the pointers are not signed here, so a signature is neither made nor taken away.
    if w & 0xFFFF_C000 == 0xDAC1_0000 || w & 0xFFFF_FBE0 == 0xDAC1_43E0 { *c.pc += 4; return true; }
    if w & 0xFFE0_FC00 == 0x9AC0_3000 { return pacga(c, w); }
    if w == 0xD65F_0BFF || w == 0xD65F_0FFF { *c.pc = c.x[30]; return true; } // retaa, retab
    if w & 0xFEDF_F800 == 0xD61F_0800 && rn != 31 { // bra*, blra*
        let to = c.x[rn as usize];
        if w & 1 << 21 != 0 { c.x[30] = *c.pc + 4; }
        *c.pc = to;
        return true;
    }
    if w & 0xFF20_0400 == 0xF820_0400 { // ldraa, ldrab
        let imm = ((w >> 12 & 0x1FF) as i64 - (w >> 13 & 0x200) as i64) * 8;
        let at = c.base(rn).wrapping_add(imm as u64);
        if !crate::run::vm::inside(at, 8) { return false; }
        c.set(rd, unsafe { (at as *const u64).read_volatile() });
        if w & 1 << 11 != 0 { if rn == 31 { *c.sp = at; } else { c.x[rn as usize] = at; } }
        *c.pc += 4;
        return true;
    }
    false
}

/// The same value as the plain form in rewrite::pac_word, so that code in a file and code made at run time agree.
fn pacga(c: &mut Cpu, w: u32) -> bool {
    let (rd, rn, rm) = (w & 31, w >> 5 & 31, w >> 16 & 31);
    // rm 31 is sp: orr rd, xzr, rn. Else eor rd, rn, rm, ror #13.
    let v = if rm == 31 { c.get(rn) } else { c.get(rn) ^ c.get(rm).rotate_right(13) };
    c.set(rd, v);
    *c.pc += 4;
    true
}

/// A double to 32 bits as JavaScript has it: modulo 2^32. Z says that nothing was lost.
fn jscvt(c: &mut Cpu, rd: u32, rn: u32) -> bool {
    let Some(fp) = &mut c.fp else { return false };
    let bits = fp.v[rn as usize] as u64;
    let (e, frac) = ((bits >> 52 & 0x7FF) as i32, bits & ((1 << 52) - 1));
    let mut v = 0u32;
    let mut cause = 0;
    if e == 0x7FF { cause = 1; } // NaN and infinity
    else if e < 1023 { if e != 0 || frac != 0 { cause = if e == 0 && fp.fpcr & 1 << 24 != 0 { 1 << 7 } else { 1 << 4 }; } }
    else {
        let (shift, all) = (e - 1023, 1u64 << 52 | frac);
        let (size, whole) = match shift { 0..=51 => (all >> (52 - shift), all & ((1 << (52 - shift)) - 1) == 0), 52..=83 => (all << (shift - 52), true), _ => (0, true) };
        let minus = bits >> 63 != 0;
        v = if minus { size.wrapping_neg() } else { size } as u32;
        let fits = shift <= 31 && size <= if minus { 1 << 31 } else { (1 << 31) - 1 };
        cause = if !fits { 1 } else if !whole { 1 << 4 } else { 0 };
    }
    fp.fpsr |= cause;
    c.set(rd, v as u64);
    c.flags(if cause == 0 && bits != 1 << 63 { Z } else { 0 });
    true
}

/// FRINT32Z, FRINT32X, FRINT64Z and FRINT64X of one number.
fn frintts(c: &mut Cpu, w: u32) -> bool {
    let Some(fp) = &mut c.fp else { return false };
    let (double, x, wide) = (w & 1 << 22 != 0, w & 1 << 15 != 0, w & 1 << 16 != 0);
    let raw = fp.v[(w >> 5 & 31) as usize] as u64;
    let v = if double { f64::from_bits(raw) } else { f32::from_bits(raw as u32) as f64 };
    let mut r = match (x, fp.fpcr >> 22 & 3) { (false, _) | (_, 3) => v.trunc(), (_, 0) => v.round_ties_even(), (_, 1) => v.ceil(), _ => v.floor() };
    let limit = if wide { 9223372036854775808.0 } else { 2147483648.0 };
    if v.is_nan() || r < -limit || r >= limit { r = -limit; fp.fpsr |= 1; } else if r != v { fp.fpsr |= 1 << 4; }
    fp.v[(w & 31) as usize] = if double { r.to_bits() as u128 } else { (r as f32).to_bits() as u128 };
    true
}

/// A load that later ones wait for. `kind` 1: zeros above, 2: the sign to 64 bits, 3: to 32.
fn load(c: &mut Cpu, size: u32, kind: u32, at: u64, rt: u32) -> bool {
    let len = 1 << size;
    if !crate::run::vm::inside(at, len) { return false; }
    let v = unsafe {
        if at % len != 0 { // what ARMv8.4 allows inside 16 bytes
            let mut b = [0u8; 8];
            std::ptr::copy_nonoverlapping(at as *const u8, b.as_mut_ptr(), len as usize);
            std::sync::atomic::fence(SeqCst);
            u64::from_le_bytes(b)
        } else {
            match size { 0 => (*(at as *const std::sync::atomic::AtomicU8)).load(Acquire) as u64, 1 => (*(at as *const std::sync::atomic::AtomicU16)).load(Acquire) as u64,
                2 => (*(at as *const AtomicU32)).load(Acquire) as u64, _ => (*(at as *const AtomicU64)).load(Acquire) }
        }
    };
    let up = 64 - 8 * len as u32;
    let v = match kind { 1 => v, k => { let s = ((v << up) as i64 >> up) as u64; if k == 2 { s } else { s as u32 as u64 } } };
    c.set(rt, v);
    true
}

fn store(size: u32, at: u64, v: u64) -> bool {
    let len = 1u64 << size;
    if !crate::run::vm::inside(at, len) { return false; }
    unsafe {
        if at % len != 0 {
            std::sync::atomic::fence(SeqCst);
            std::ptr::copy_nonoverlapping(v.to_le_bytes().as_ptr(), at as *mut u8, len as usize);
            return true;
        }
        match size { 0 => (*(at as *const std::sync::atomic::AtomicU8)).store(v as u8, Release), 1 => (*(at as *const std::sync::atomic::AtomicU16)).store(v as u16, Release),
            2 => (*(at as *const AtomicU32)).store(v as u32, Release), _ => (*(at as *const AtomicU64)).store(v, Release) }
    }
    true
}

/// Flags, timing and counters.
fn system(c: &mut Cpu, w: u32) -> bool {
    let f = *c.pstate;
    let bit = |b: u64| f & b != 0;
    let on = |b: bool, v: u64| if b { v } else { 0 };
    let x = c.get(w >> 5 & 31);
    match w {
        0xD500_401F => c.flags(f & (N | Z | V) | on(!bit(C), C)), // cfinv
        0xD500_403F => c.flags(on(!bit(C) && !bit(Z), N) | on(bit(Z) && bit(C), Z) | on(bit(C) || bit(Z), C) | on(!bit(C) && bit(Z), V)), // xaflag
        0xD500_405F => c.flags(on(bit(Z) || bit(V), Z) | on(bit(C) && !bit(V), C)), // axflag
        0xD503_30FF => std::sync::atomic::fence(SeqCst), // sb: the return from the signal is one
        _ if w & 0xFFFF_F0FF == 0xD503_405F => {}        // msr dit, #imm
        _ => match w & !31 {
            0xD53B_42A0 => c.set(w & 31, 0), // mrs dit
            0xD51B_42A0 => {}
            #[cfg(target_arch = "aarch64")]
            0xD53B_E000 | 0xD53B_E020 | 0xD53B_E040 => { // cntfrq, cntpct, cntvct
                let v: u64;
                unsafe { if w & !31 == 0xD53B_E000 { std::arch::asm!("mrs {}, cntfrq_el0", out(reg) v) } else { std::arch::asm!("isb", "mrs {}, cntvct_el0", out(reg) v) } }
                c.set(w & 31, v);
            }
            _ if w & 0xFFE0_7C10 == 0xBA00_0400 => { // rmif: the low four bits of the turned register, where the mask says so
                let (from, mask) = (x.rotate_right(w >> 15 & 63) & 15, (w & 15) as u64);
                c.flags(f & (N | Z | C | V) & !(mask << 28) | (from & mask) << 28);
            }
            _ if w & 0xFFFF_BC1F == 0x3A00_080D => { // setf8, setf16
                let top = if w & 1 << 14 != 0 { 15 } else { 7 };
                c.flags(f & C | on(x >> top & 1 != 0, N) | on(x & ((2 << top) - 1) == 0, Z) | on((x >> (top + 1) ^ x >> top) & 1 != 0, V));
            }
            _ => return false,
        },
    }
    true
}

/// EOR3, BCAX, RAX1, XAR and the four of SHA512.
fn sha(c: &mut Cpu, w: u32) -> bool {
    let Some(fp) = &mut c.fp else { return false };
    let v = |r: u32| fp.v[(r & 31) as usize];
    let two = |a: u128| [a as u64, (a >> 64) as u64];
    let (n, m, a, d) = (v(w >> 5), v(w >> 16), v(w >> 10), v(w));
    let (x, y, was) = (two(n), two(m), two(d));
    let r = |v: u64, a: u32, b: u32, c: u32| v.rotate_right(a) ^ v.rotate_right(b) ^ v.rotate_right(c);
    let out = |t: [u64; 2]| t[0] as u128 | (t[1] as u128) << 64;
    let new = if w & 0xFFE0_8000 == 0xCE00_0000 { n ^ m ^ a }
        else if w & 0xFFE0_8000 == 0xCE20_0000 { n ^ m & !a }
        else if w & 0xFFE0_FC00 == 0xCE60_8C00 { out([x[0] ^ y[0].rotate_left(1), x[1] ^ y[1].rotate_left(1)]) }
        else if w & 0xFFE0_0000 == 0xCE80_0000 { let k = w >> 10 & 63; out([(x[0] ^ y[0]).rotate_right(k), (x[1] ^ y[1]).rotate_right(k)]) }
        else if w & 0xFFFF_FC00 == 0xCEC0_8000 {
            let s = |v: u64| v.rotate_right(1) ^ v.rotate_right(8) ^ v >> 7;
            out([was[0].wrapping_add(s(was[1])), was[1].wrapping_add(s(x[0]))])
        } else if w & 0xFFE0_FC00 == 0xCE60_8000 {
            let t1 = (y[1] & x[0] ^ !y[1] & x[1]).wrapping_add(r(y[1], 14, 18, 41)).wrapping_add(was[1]);
            let t = t1.wrapping_add(y[0]);
            out([(t & y[1] ^ !t & x[0]).wrapping_add(r(t, 14, 18, 41)).wrapping_add(was[0]), t1])
        } else if w & 0xFFE0_FC00 == 0xCE60_8400 {
            let t1 = (x[0] & y[1] ^ x[0] & y[0] ^ y[1] & y[0]).wrapping_add(r(y[0], 28, 34, 39)).wrapping_add(was[1]);
            out([(t1 & y[0] ^ t1 & y[1] ^ y[1] & y[0]).wrapping_add(r(t1, 28, 34, 39)).wrapping_add(was[0]), t1])
        } else if w & 0xFFE0_FC00 == 0xCE60_8800 {
            let s = |v: u64| v.rotate_right(19) ^ v.rotate_right(61) ^ v >> 6;
            out([was[0].wrapping_add(s(x[0])).wrapping_add(y[0]), was[1].wrapping_add(s(x[1])).wrapping_add(y[1])])
        } else { return false };
    fp.v[(w & 31) as usize] = new;
    true
}

#[cfg(all(test, target_arch = "aarch64"))]
mod tests {
    use super::*;

    /// One instruction as the CPU does it: x0 and x1, the flags, and v0 to v3 in and out.
    fn native(w: u32, x: &mut [u64; 2], flags: &mut u64, fp: &mut Fp) {
        // x2: x, x3: flags, x4: v. ld1 {v0.2d-v3.2d}, [x4]; msr nzcv; msr fpcr; msr fpsr, xzr; ldp x0, x1 … and back.
        let words = [0xAA00_03E9, 0x4C40_2C40, 0xD51B_4201, 0xD51B_4403, 0xD51B_443F, 0xA940_0520, w, 0xA900_0520, 0x4C00_2C40, 0xD53B_4200, 0xD53B_4421, 0xF900_0080, 0xF900_0481, 0xD51B_441F, 0xD65F_03C0u32];
        unsafe {
            let p = libc::mmap(std::ptr::null_mut(), 4096, 3, libc::MAP_PRIVATE | libc::MAP_ANONYMOUS, -1, 0) as *mut u32;
            std::ptr::copy_nonoverlapping(words.as_ptr(), p, words.len());
            crate::run::clear_cache(p as u64, 4096);
            libc::mprotect(p as _, 4096, 5);
            let f: extern "C" fn(*mut u64, u64, *mut u128, u64, *mut u64) = std::mem::transmute(p);
            let mut out = [0u64; 2];
            f(x.as_mut_ptr(), *flags, fp.v.as_mut_ptr(), fp.fpcr as u64, out.as_mut_ptr());
            (*flags, fp.fpsr) = (out[0], out[1] as u32);
            libc::munmap(p as _, 4096);
        }
    }

    /// Each instruction against the CPU's own, where the CPU has it: QEMU's has them all.
    #[test]
    fn software_does_what_the_cpu_does() {
        let caps = unsafe { (libc::getauxval(libc::AT_HWCAP), libc::getauxval(libc::AT_HWCAP2)) };
        let mut tried = 0;
        let numbers = [0.0f64, -0.0, 1.0, -1.0, 1.5, -2.5, 0.5, 2147483647.0, 2147483648.0, -2147483648.0, -2147483649.0, 4294967296.0, 4294967301.0, 1e15 + 1.0, -1e19, 1e22, 1e300, 5e-324, 9.3e18, -9223372036854775808.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY];
        let mut vectors: Vec<[u128; 4]> = numbers.iter().map(|n| [7, n.to_bits() as u128, 3, 9]).collect();
        vectors.extend(numbers.iter().map(|n| [7, (*n as f32).to_bits() as u128, 3, 9]));
        let mut seed = 0x9E37_79B9_7F4A_7C15_F39C_C060_5CED_C834u128;
        for _ in 0..20 { vectors.push([0; 4].map(|_: i32| { seed = seed.wrapping_mul(0x2360_ED05_1FC6_5DA4_4385_DF64_9FCC_F645).wrapping_add(0x5851_F42D_4C95_7F2D); seed ^ seed >> 61 })); }
        // The instruction and the CPU's word for having it. Registers 0 to 2, and a third of the vectors as v3.
        let mut ops: Vec<(u32, bool)> = vec![(0x1E7E_0020, caps.0 & libc::HWCAP_JSCVT != 0)];
        for k in [0x1E28_4020u32, 0x1E28_C020, 0x1E29_4020, 0x1E29_C020] { ops.extend([k, k | 1 << 22].map(|w| (w, caps.1 & 1 << 8 != 0))); }
        ops.extend([0xCE02_0C20, 0xCE22_0C20, 0xCE62_8C20, 0xCE82_0020, 0xCE82_5420].map(|w| (w, caps.0 & libc::HWCAP_SHA3 != 0)));
        ops.extend([0xCEC0_8020, 0xCE62_8020, 0xCE62_8420, 0xCE62_8820].map(|w| (w, caps.0 & libc::HWCAP_SHA512 != 0)));
        ops.extend([0xD500_401F, 0xBA00_0420, 0xBA05_042F, 0xBA1F_8429, 0x3A00_082D, 0x3A00_482D].map(|w| (w, caps.0 & libc::HWCAP_FLAGM != 0)));
        ops.extend([0xD500_403F, 0xD500_405F].map(|w| (w, caps.1 & 1 << 7 != 0)));
        for (w, has) in ops { for v in &vectors { for flags in 0..16u64 { for mode in 0..4u32 {
            if !has || (w >> 24 != 0x1E && mode != 0) || (w >> 24 == 0x1E || w >> 24 == 0xCE) && flags % 5 != 0 { continue; }
            let make = || { let mut all = [0u128; 32]; all[..4].copy_from_slice(v); Fp { head: [0; 2], fpsr: 0, fpcr: mode << 22, v: all } };
            let (mut a, mut b, start) = (make(), make(), [1u64, v[1] as u64 ^ v[2] as u64]);
            let (mut xa, mut fa) = (start, flags << 28);
            native(w, &mut xa, &mut fa, &mut a);
            let (mut x, mut sp, mut pc, mut fb) = ([0u64; 31], 0, 0, flags << 28);
            x[..2].copy_from_slice(&start);
            assert!(emulate(&mut Cpu { x: &mut x, sp: &mut sp, pc: &mut pc, pstate: &mut fb, fp: Some(&mut b) }, w));
            assert_eq!(([x[0], x[1]], fb, &b.v[..4], b.fpsr & 0x9F, pc), (xa, fa, &a.v[..4], a.fpsr & 0x9F, 4), "{w:#x} of {v:x?}, flags {flags}, mode {mode}");
            tried += 1;
        } } } }
        println!("{tried} compared");
    }

    /// Code made at run time by JavaScriptCore: `pacib x30, sp; ldraa; braa` and the like leave plain pointers.
    #[test]
    fn signatures_are_nothing() {
        let run = |w: u32, x: &mut [u64; 31]| { let (mut sp, mut pc, mut f) = (0x99, 0x1000, 0); let r = emulate(&mut Cpu { x, sp: &mut sp, pc: &mut pc, pstate: &mut f, fp: None }, w); (r, pc) };
        let mut x = [0u64; 31];
        (x[5], x[16], x[30]) = (0x5000, 0x77, 0x3000);
        assert_eq!(run(0xD71F_0CB0, &mut x), (true, 0x5000)); // brab x5, x16: where Safari ended on Snapdragon 695
        assert_eq!((run(0xD73F_0CB0, &mut x), x[30]), ((true, 0x5000), 0x1004)); // blrab
        assert_eq!(run(0xD65F_0FFF, &mut x), (true, 0x1004)); // retab
        assert_eq!((run(0xDAC1_0A05, &mut x), x[5]), ((true, 0x1004), 0x5000)); // pacda x5, x16
        assert_eq!((run(0x9AC1_3000 | 5 << 5, &mut x), x[0]), ((true, 0x1004), 0x5000)); // pacga x0, x5, x1
        assert!(!run(0xD420_0020, &mut x).0 && !run(0, &mut x).0);
    }

    /// As the kernel's struct fpsimd_context.
    #[test]
    fn the_signals_registers_are_the_programs() {
        assert_eq!((std::mem::offset_of!(Fp, v), std::mem::size_of::<Fp>()), (16, 528));
    }
}
