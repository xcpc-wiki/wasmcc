pub(super) fn uleb(b: &mut Vec<u8>, mut n: u32) {
    loop {
        let x = (n & 127) as u8;
        n >>= 7;
        b.push(x | if n != 0 { 128 } else { 0 });
        if n == 0 {
            break;
        }
    }
}
pub(super) fn sleb(b: &mut Vec<u8>, mut n: i32) {
    loop {
        let x = (n & 127) as u8;
        n >>= 7;
        let done = (n == 0 && x & 64 == 0) || (n == -1 && x & 64 != 0);
        b.push(x | if done { 0 } else { 128 });
        if done {
            break;
        }
    }
}
pub(super) fn sleb64(b: &mut Vec<u8>, mut n: i64) {
    loop {
        let x = (n & 127) as u8;
        n >>= 7;
        let done = (n == 0 && x & 64 == 0) || (n == -1 && x & 64 != 0);
        b.push(x | if done { 0 } else { 128 });
        if done {
            break;
        }
    }
}
pub(super) fn constant(b: &mut Vec<u8>, n: i32) {
    b.push(0x41);
    sleb(b, n);
}
pub(super) fn op_index(b: &mut Vec<u8>, op: u8, index: u32) {
    b.push(op);
    uleb(b, index);
}
pub(super) fn name_bytes(b: &mut Vec<u8>, s: &str) {
    uleb(b, s.len() as u32);
    b.extend_from_slice(s.as_bytes());
}
pub(super) fn section(b: &mut Vec<u8>, id: u8, body: Vec<u8>) {
    b.push(id);
    uleb(b, body.len() as u32);
    b.extend(body);
}
