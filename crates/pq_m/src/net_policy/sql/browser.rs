//! SQL Server Browser (MC-SQLR): TCP port of a named instance.

use super::*;
use std::net::UdpSocket;

const CLNT_UCAST_INST: u8 = 0x04;
const SVR_RESP: u8 = 0x05;

/// `ServerName;h;InstanceName;i;IsClustered;No;Version;v;tcp;1433;;`
fn parse(reply: &[u8], instance: &str) -> Option<u16> {
    let [SVR_RESP, low, high, data @ ..] = reply else {
        return None;
    };
    let data = data.get(..usize::from(u16::from_le_bytes([*low, *high])))?;
    let fields: Vec<_> = data.split(|&b| b == b';').collect();
    let value = |key: &str| {
        fields
            .chunks_exact(2)
            .find(|pair| pair[0].eq_ignore_ascii_case(key.as_bytes()))
            .map(|pair| pair[1])
    };
    if !value("InstanceName")?.eq_ignore_ascii_case(instance.as_bytes()) {
        return None;
    }
    std::str::from_utf8(value("tcp")?)
        .ok()?
        .parse()
        .ok()
        .filter(|&port| port != 0)
}

pub(super) fn port(addresses: &[SocketAddr], instance: &str, deadline: Instant) -> R<u16> {
    let mut request = vec![CLNT_UCAST_INST];
    request.extend_from_slice(instance.as_bytes());
    request.push(0);
    for address in addresses {
        let left = deadline
            .saturating_duration_since(Instant::now())
            .min(Duration::from_secs(5));
        if left.is_zero() {
            break;
        }
        let local: SocketAddr = if address.is_ipv4() {
            ([0, 0, 0, 0], 0).into()
        } else {
            ([0u16; 8], 0).into()
        };
        let exchange = || -> io::Result<Vec<u8>> {
            let socket = UdpSocket::bind(local)?;
            socket.connect(address)?;
            socket.set_read_timeout(Some(left))?;
            socket.send(&request)?;
            let mut reply = vec![0; 4096];
            let read = socket.recv(&mut reply)?;
            reply.truncate(read);
            Ok(reply)
        };
        if let Some(port) = exchange().ok().and_then(|reply| parse(&reply, instance)) {
            return Ok(port);
        }
    }
    Err(fail(
        "SQL Server Browser did not report a TCP port for that instance.",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asks_the_browser_for_the_instance_port() {
        let server = UdpSocket::bind("127.0.0.1:0").unwrap();
        let address = server.local_addr().unwrap();
        let answer = std::thread::spawn(move || {
            let mut request = [0; 64];
            let (read, client) = server.recv_from(&mut request).unwrap();
            assert_eq!(&request[..read], b"\x04ventas\0");
            let data = b"ServerName;H;InstanceName;VENTAS;IsClustered;No;tcp;51433;;";
            let mut reply = vec![SVR_RESP, data.len() as u8, 0];
            reply.extend_from_slice(data);
            server.send_to(&reply, client).unwrap();
        });
        let deadline = Instant::now() + Duration::from_secs(5);
        assert_eq!(port(&[address], "ventas", deadline).unwrap(), 51433);
        answer.join().unwrap();
        assert_eq!(parse(b"\x05\x04\x00tcp;", "ventas"), None);
    }
}
