use if_addrs::{IfAddr, Ifv4Addr};
use mdns_sd::{IfKind, ServiceDaemon, ServiceEvent};
use std::{
    collections::BTreeSet,
    net::{Ipv4Addr, SocketAddrV4},
    time::{Duration, Instant},
};
use windows_sys::Win32::Storage::IscsiDisc::{
    ISCSI_TARGET_PORTAL_INFOW, ReportIScsiSendTargetPortalsW,
};

const SERVICE: &str = "_tgtdock._tcp.local.";
pub const DEFAULT_PORT: u16 = 8326;

#[derive(Clone, Copy)]
pub struct Candidate {
    pub address: SocketAddrV4,
    pub advertised: bool,
}

fn portals() -> Vec<Ipv4Addr> {
    let mut entries = vec![ISCSI_TARGET_PORTAL_INFOW::default(); 256];
    let mut count = entries.len() as u32;
    // SAFETY: count is the capacity in records. Never consume a partial result.
    if unsafe { ReportIScsiSendTargetPortalsW(&mut count, entries.as_mut_ptr()) } != 0 {
        return vec![];
    }
    entries
        .iter()
        .take(count as usize)
        .filter_map(|p| {
            let end = p.Address.iter().position(|c| *c == 0)?;
            String::from_utf16(&p.Address[..end]).ok()?.parse().ok()
        })
        .collect()
}

fn local(ip: Ipv4Addr, networks: &[Ifv4Addr]) -> bool {
    !ip.is_unspecified()
        && !ip.is_loopback()
        && !ip.is_multicast()
        && !ip.is_broadcast()
        && networks.iter().any(|net| {
            let network = net.ip & net.netmask;
            net.prefixlen > 0
                && ip & net.netmask == network
                && (net.prefixlen >= 31 || (ip != network && ip != network | !net.netmask))
        })
}

fn browse(
    daemon: &ServiceDaemon,
    networks: &[Ifv4Addr],
) -> mdns_sd::Result<BTreeSet<SocketAddrV4>> {
    daemon.disable_interface(IfKind::All)?;
    daemon.enable_interface(
        networks
            .iter()
            .map(|n| IfKind::Addr(n.ip.into()))
            .collect::<Vec<_>>(),
    )?;
    let events = daemon.browse(SERVICE)?;
    let deadline = Instant::now() + Duration::from_secs(3);
    let mut found = BTreeSet::new();
    while Instant::now() < deadline && found.len() < 64 {
        let Ok(event) = events.recv_deadline(deadline) else {
            break;
        };
        if let ServiceEvent::ServiceResolved(info) = event
            && info.ty_domain == SERVICE
            && info.get_port() >= 1024
        {
            for ip in info.get_addresses_v4() {
                if local(ip, networks) {
                    found.insert(SocketAddrV4::new(ip, info.get_port()));
                }
            }
        }
    }
    Ok(found)
}

fn candidates(found: BTreeSet<SocketAddrV4>, registered: BTreeSet<Ipv4Addr>) -> Vec<Candidate> {
    let mut results = Vec::new();
    for &address in &found {
        results.push(Candidate {
            address,
            advertised: true,
        });
    }
    for ip in registered {
        if !found.iter().any(|a| *a.ip() == ip) {
            results.push(Candidate {
                address: SocketAddrV4::new(ip, DEFAULT_PORT),
                advertised: false,
            });
        }
    }
    results
}

pub fn search() -> Vec<Candidate> {
    let networks = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter(|i| i.is_oper_up() && !i.is_loopback() && !i.is_p2p())
        .filter_map(|i| match i.addr {
            IfAddr::V4(v4) => Some(v4),
            _ => None,
        })
        .collect::<Vec<_>>();
    if networks.is_empty() {
        return vec![];
    }
    let registered = portals()
        .into_iter()
        .filter(|ip| local(*ip, &networks))
        .collect();
    let found = ServiceDaemon::new()
        .and_then(|daemon| {
            let result = browse(&daemon, &networks);
            let _ = daemon.shutdown();
            result
        })
        .unwrap_or_default();
    candidates(found, registered)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovery_stays_on_link_and_filters_broadcasts() {
        let nets = [Ifv4Addr {
            ip: "192.0.2.20".parse().unwrap(),
            netmask: "255.255.255.0".parse().unwrap(),
            prefixlen: 24,
            broadcast: None,
        }];
        assert!(local("192.0.2.10".parse().unwrap(), &nets));
        for addr in [
            "192.0.2.0",
            "192.0.2.255",
            "192.0.3.1",
            "127.0.0.1",
            "224.0.0.251",
        ] {
            assert!(!local(addr.parse().unwrap(), &nets));
        }
    }

    #[test]
    fn custom_management_port_wins_over_a_portal_hint() {
        let web: SocketAddrV4 = "192.0.2.5:9443".parse().unwrap();
        let other = "192.0.2.6".parse().unwrap();
        let result = candidates([web].into(), [*web.ip(), other, other].into());
        assert_eq!(result.len(), 2);
        assert!(result[0].advertised);
        assert_eq!(result[0].address, web);
        assert!(!result[1].advertised);
        assert_eq!(result[1].address, SocketAddrV4::new(other, 8326));
    }
}
