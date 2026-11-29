use super::*;

pub(super) fn allocation_body(try_allocate: u32) -> Vec<u8> {
    let mut code = vec![1, 1, 0x7f, 0x20, 0]; // Local 1: allocated address.
    op_index(&mut code, 0x10, try_allocate);
    code.extend([0x22, 1, 0x45, 0x04, 0x40, 0x00, 0x0b, 0x20, 1, 0x0b]);
    code
}

pub(super) fn try_allocation_body() -> Vec<u8> {
    // Parameter 0: unsigned byte count (i64). Locals: bucket, header, capacity, end, head address.
    let mut code = vec![1, 5, 0x7f, 0x20, 0, 0x42];
    sleb(&mut code, MEMORY_BYTES);
    code.extend([0x56, 0x04, 0x40, 0x41, 0, 0x0f, 0x0b]); // Too large for any size class.
    code.extend([0x20, 0, 0xa7, 0x21, 3]); // Narrow only after validating the byte count.

    op_index(&mut code, 0x20, 3);
    constant(&mut code, 8);
    code.extend([0x4d, 0x04, 0x7f]); // bytes <= 8 ? bucket 0 : ceil(log2(bytes)) - 3
    constant(&mut code, 0);
    code.push(0x05);
    constant(&mut code, 32);
    op_index(&mut code, 0x20, 3);
    constant(&mut code, 1);
    code.extend([0x6b, 0x67, 0x6b]);
    constant(&mut code, 3);
    code.extend([0x6b, 0x0b]);
    op_index(&mut code, 0x21, 1);
    constant(&mut code, 8);
    op_index(&mut code, 0x20, 1);
    code.push(0x74);
    op_index(&mut code, 0x21, 3);

    code.extend([0x23, 4]);
    op_index(&mut code, 0x20, 1);
    constant(&mut code, 4);
    code.extend([0x6c, 0x6a]);
    op_index(&mut code, 0x22, 5);
    code.extend([0x28, 2, 0]);
    op_index(&mut code, 0x22, 2);
    code.extend([0x04, 0x40]);
    // Reuse only this size class; unlink its first free block in constant time.
    op_index(&mut code, 0x20, 5);
    op_index(&mut code, 0x20, 2);
    code.extend([0x28, 2, 4, 0x36, 2, 0]);
    code.push(0x05);
    code.extend([0x23, 1]);
    op_index(&mut code, 0x22, 2);
    constant(&mut code, 8);
    code.push(0x6a);
    op_index(&mut code, 0x20, 3);
    code.push(0x6a);
    // The heap end and slot capacity are both at most MEMORY_BYTES. Their sum
    // with the header fits unsigned i32; memory.grow enforces the real limit.
    op_index(&mut code, 0x22, 4);
    code.extend([0x3f, 0]);
    constant(&mut code, 65536);
    code.extend([0x6c, 0x4b, 0x04, 0x40]);
    op_index(&mut code, 0x20, 4);
    constant(&mut code, 65535);
    code.push(0x6a);
    constant(&mut code, 16);
    code.extend([0x76, 0x3f, 0, 0x6b, 0x40, 0]);
    constant(&mut code, -1);
    code.extend([0x46, 0x04, 0x40, 0x41, 0, 0x0f, 0x0b, 0x0b]);
    op_index(&mut code, 0x20, 4);
    code.extend([0x24, 1, 0x0b]);

    // The header stores the bucket and (while free) its next link.
    op_index(&mut code, 0x20, 2);
    op_index(&mut code, 0x20, 1);
    code.extend([0x36, 2, 0]);
    op_index(&mut code, 0x20, 2);
    constant(&mut code, 8);
    code.push(0x6a);
    code.push(0x0b);
    code
}

pub(super) fn deallocation_body() -> Vec<u8> {
    // Parameter 0: payload. Locals: header, bucket, head address.
    let mut code = vec![1, 3, 0x7f];
    op_index(&mut code, 0x20, 0);
    code.extend([0x45, 0x04, 0x40]);
    constant(&mut code, 0);
    code.extend([0x0f, 0x0b]);
    op_index(&mut code, 0x20, 0);
    constant(&mut code, 8);
    code.push(0x6b);
    op_index(&mut code, 0x22, 1);
    code.extend([0x28, 2, 0]);
    op_index(&mut code, 0x21, 2);
    code.extend([0x23, 4]);
    op_index(&mut code, 0x20, 2);
    constant(&mut code, 4);
    code.extend([0x6c, 0x6a]);
    op_index(&mut code, 0x21, 3);
    op_index(&mut code, 0x20, 1);
    op_index(&mut code, 0x20, 3);
    code.extend([0x28, 2, 0, 0x36, 2, 4]);
    op_index(&mut code, 0x20, 3);
    op_index(&mut code, 0x20, 1);
    code.extend([0x36, 2, 0]);
    constant(&mut code, 0);
    code.push(0x0b);
    code
}
