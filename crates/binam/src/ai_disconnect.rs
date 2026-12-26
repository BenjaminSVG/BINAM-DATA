//! tiny_http exposes a writer but no socket reader after consuming the request.
#![cfg(windows)]

use std::{
    mem::{offset_of, size_of},
    net::SocketAddr,
    ptr,
};
use windows_sys::Win32::{
    Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS},
    NetworkManagement::IpHelper::{
        GetExtendedTcpTable, MIB_TCP6ROW_OWNER_PID, MIB_TCP6TABLE_OWNER_PID, MIB_TCPROW_OWNER_PID,
        MIB_TCPTABLE_OWNER_PID, MIB_TCP_STATE_ESTAB, TCP_TABLE_OWNER_PID_ALL,
    },
    Networking::WinSock::{AF_INET, AF_INET6},
};

/// Writes to a TCP socket can succeed after the peer has sent FIN. Check the
/// kernel state so an idle provider can be cancelled even if writes still succeed.
pub(crate) fn client_closed(local: SocketAddr, peer: SocketAddr) -> bool {
    let pid = std::process::id();
    let port = |value| u16::from_be(value as u16);
    let state = match (local, peer) {
        (SocketAddr::V4(local), SocketAddr::V4(peer)) => {
            let local_ip = u32::from_ne_bytes(local.ip().octets());
            let peer_ip = u32::from_ne_bytes(peer.ip().octets());
            tcp_state::<MIB_TCPROW_OWNER_PID>(
                AF_INET,
                offset_of!(MIB_TCPTABLE_OWNER_PID, table),
                |row| {
                    (row.dwOwningPid == pid
                        && row.dwLocalAddr == local_ip
                        && row.dwRemoteAddr == peer_ip
                        && port(row.dwLocalPort) == local.port()
                        && port(row.dwRemotePort) == peer.port())
                    .then_some(row.dwState)
                },
            )
        }
        (SocketAddr::V6(local), SocketAddr::V6(peer)) => tcp_state::<MIB_TCP6ROW_OWNER_PID>(
            AF_INET6,
            offset_of!(MIB_TCP6TABLE_OWNER_PID, table),
            |row| {
                (row.dwOwningPid == pid
                    && row.ucLocalAddr == local.ip().octets()
                    && row.ucRemoteAddr == peer.ip().octets()
                    && port(row.dwLocalPort) == local.port()
                    && port(row.dwRemotePort) == peer.port())
                .then_some(row.dwState)
            },
        ),
        _ => None,
    };
    // If the OS lookup is unavailable, the SSE writer can still detect a reset.
    state.is_some_and(|state| state != Some(MIB_TCP_STATE_ESTAB as u32))
}

/// The two MIB row representations used here are C records of integers and
/// arrays of bytes, so every bit pattern returned in a record is valid.
fn tcp_state<Row: Copy>(
    family: u16,
    offset: usize,
    state_of: impl Fn(&Row) -> Option<u32>,
) -> Option<Option<u32>> {
    let mut size = 0;
    // The first query measures the required buffer, the second fills it.
    let status = unsafe {
        GetExtendedTcpTable(
            ptr::null_mut(),
            &mut size,
            0,
            family.into(),
            TCP_TABLE_OWNER_PID_ALL,
            0,
        )
    };
    if status != ERROR_INSUFFICIENT_BUFFER || !(4..=1024 * 1024).contains(&size) {
        return None;
    }
    let mut buffer = vec![0u32; (size as usize).div_ceil(size_of::<u32>())];
    let status = unsafe {
        GetExtendedTcpTable(
            buffer.as_mut_ptr().cast(),
            &mut size,
            0,
            family.into(),
            TCP_TABLE_OWNER_PID_ALL,
            0,
        )
    };
    if status != ERROR_SUCCESS {
        return None;
    }
    let count = buffer[0] as usize;
    let end = offset.checked_add(count.checked_mul(size_of::<Row>())?)?;
    if end > buffer.len() * size_of::<u32>() {
        return None;
    }
    let bytes = buffer.as_ptr().cast::<u8>();
    for index in 0..count {
        // The record boundaries are checked against the allocation above.
        let row = unsafe {
            bytes
                .add(offset + index * size_of::<Row>())
                .cast::<Row>()
                .read_unaligned()
        };
        if let Some(state) = state_of(&row) {
            return Some(Some(state));
        }
    }
    Some(None)
}
