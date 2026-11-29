//! Content-Length transport only; protocol state and diagnostics live in Server.
use super::{Exit, Server};
use std::io::{self, BufRead, Write};

/// Read one LSP frame. EOF between frames is distinct from a truncated frame.
pub fn read_message(input: &mut impl BufRead) -> io::Result<Option<Vec<u8>>> {
    let mut header = String::new();
    let mut length = None;
    let mut started = false;
    loop {
        header.clear();
        if input.read_line(&mut header)? == 0 {
            return if started {
                Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "Truncated LSP headers",
                ))
            } else {
                Ok(None)
            };
        }
        started = true;
        if header == "\r\n" {
            break;
        }
        let line = header.strip_suffix("\r\n").ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidData, "LSP headers require CRLF")
        })?;
        let (name, value) = line
            .split_once(':')
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "Invalid LSP header"))?;
        if name.eq_ignore_ascii_case("Content-Length") {
            let value = value.trim();
            if length.is_some()
                || value.is_empty()
                || !value.bytes().all(|byte| byte.is_ascii_digit())
            {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Invalid Content-Length",
                ));
            }
            length = Some(value.parse::<usize>().map_err(|_| {
                io::Error::new(io::ErrorKind::InvalidData, "Invalid Content-Length")
            })?);
        }
    }
    let length = length
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "Missing Content-Length"))?;
    let mut bytes = vec![0; length];
    input.read_exact(&mut bytes)?;
    Ok(Some(bytes))
}

/// Flush every outbound message, including when the input remains open.
pub fn serve(input: &mut impl BufRead, output: &mut impl Write) -> io::Result<Exit> {
    let mut server = Server::new();
    loop {
        let Some(bytes) = read_message(input)? else {
            return Ok(server.eof_exit());
        };
        let reply = server.receive(&bytes);
        for message in reply.messages {
            let bytes = serde_json::to_vec(&message)?;
            write!(output, "Content-Length: {}\r\n\r\n", bytes.len())?;
            output.write_all(&bytes)?;
            output.flush()?;
        }
        if let Some(exit) = reply.exit {
            return Ok(exit);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn rejects_truncated_and_ambiguous_frames() {
        use io::ErrorKind::{InvalidData, UnexpectedEof};

        for (bytes, kind) in [
            (&b"Content-Length: 2\r\n\r\n{"[..], UnexpectedEof),
            (&b"Content-Length: 2\r\n"[..], UnexpectedEof),
            (
                &b"Content-Length: 2\r\ncontent-length: 2\r\n\r\n{}"[..],
                InvalidData,
            ),
            (&b"Content-Length: -1\r\n\r\n"[..], InvalidData),
            (&b"Content-Length: 2\n\n{}"[..], InvalidData),
            (&b"Content-Type: application/json\r\n\r\n{}"[..], InvalidData),
        ] {
            assert_eq!(
                read_message(&mut Cursor::new(bytes)).unwrap_err().kind(),
                kind,
                "{bytes:?}"
            );
        }
    }
}
