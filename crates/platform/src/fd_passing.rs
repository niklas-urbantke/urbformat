// SPDX-License-Identifier: GPL-3.0-or-later
//! Receives a file descriptor over a Unix socket (SCM_RIGHTS). macOS's
//! authopen hands over the opened drive this way after asking for the
//! administrator password.

use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::net::UnixStream;

pub fn receive_fd(socket: &UnixStream) -> io::Result<Option<OwnedFd>> {
    let mut data = [0u8; 64];
    let mut iov = libc::iovec { iov_base: data.as_mut_ptr().cast(), iov_len: data.len() };
    // u64-Feld für die Ausrichtung, die die Kontrolldaten verlangen.
    let mut control = [0u64; 8];
    // SAFETY: msghdr ist ein reines Datenstruktur, Nullen sind ein gültiger Anfangswert.
    let mut message: libc::msghdr = unsafe { std::mem::zeroed() };
    message.msg_iov = &mut iov;
    message.msg_iovlen = 1;
    message.msg_control = control.as_mut_ptr().cast();
    message.msg_controllen = std::mem::size_of_val(&control) as _;

    // SAFETY: Alle Zeiger in message zeigen auf lebende, ausreichend große Puffer.
    let received = unsafe { libc::recvmsg(socket.as_raw_fd(), &mut message, 0) };
    if received < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: CMSG_* laufen nur über den von recvmsg gefüllten Kontrollpuffer.
    unsafe {
        let mut header = libc::CMSG_FIRSTHDR(&message);
        while !header.is_null() {
            if (*header).cmsg_level == libc::SOL_SOCKET && (*header).cmsg_type == libc::SCM_RIGHTS {
                let fd = std::ptr::read_unaligned(libc::CMSG_DATA(header).cast::<libc::c_int>());
                return Ok(Some(OwnedFd::from_raw_fd(fd)));
            }
            header = libc::CMSG_NXTHDR(&message, header);
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Seek, SeekFrom, Write};

    fn send_fd(socket: &UnixStream, fd: libc::c_int) {
        let mut data = [b'x'];
        let mut iov = libc::iovec { iov_base: data.as_mut_ptr().cast(), iov_len: 1 };
        let mut control = [0u64; 8];
        // SAFETY: wie oben, hier für die Gegenrichtung im Test.
        unsafe {
            let mut message: libc::msghdr = std::mem::zeroed();
            message.msg_iov = &mut iov;
            message.msg_iovlen = 1;
            message.msg_control = control.as_mut_ptr().cast();
            message.msg_controllen = libc::CMSG_SPACE(std::mem::size_of::<libc::c_int>() as u32) as _;
            let header = libc::CMSG_FIRSTHDR(&message);
            (*header).cmsg_level = libc::SOL_SOCKET;
            (*header).cmsg_type = libc::SCM_RIGHTS;
            (*header).cmsg_len = libc::CMSG_LEN(std::mem::size_of::<libc::c_int>() as u32) as _;
            std::ptr::write_unaligned(libc::CMSG_DATA(header).cast::<libc::c_int>(), fd);
            assert!(libc::sendmsg(socket.as_raw_fd(), &message, 0) > 0);
        }
    }

    #[test]
    fn passes_an_open_file_between_sockets() {
        let mut file = tempfile::tempfile().unwrap();
        file.write_all(b"drive contents").unwrap();
        let (sender, receiver) = UnixStream::pair().unwrap();
        send_fd(&sender, file.as_raw_fd());
        let mut received = std::fs::File::from(receive_fd(&receiver).unwrap().unwrap());
        received.seek(SeekFrom::Start(0)).unwrap();
        let mut text = String::new();
        received.read_to_string(&mut text).unwrap();
        assert_eq!(text, "drive contents");
    }
}
