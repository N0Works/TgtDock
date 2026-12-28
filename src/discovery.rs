use mdns_sd::{IfKind, ServiceDaemon, ServiceInfo};
use std::{net::SocketAddrV4, time::Duration};

pub struct Advertisement {
    daemon: ServiceDaemon,
    name: String,
}

fn service(web: SocketAddrV4) -> mdns_sd::Result<ServiceInfo> {
    let ip = *web.ip();
    let id = format!("tgtdock-{:08x}-{}", u32::from(ip), web.port());
    let mut info = ServiceInfo::new(
        "_tgtdock._tcp.local.",
        &id,
        &format!("{id}.local."),
        std::net::IpAddr::V4(ip),
        web.port(),
        None,
    )?;
    info.set_interfaces(vec![IfKind::Addr(ip.into())]);
    Ok(info)
}

pub fn advertise(web: SocketAddrV4) -> Option<Advertisement> {
    if web.ip().is_loopback() {
        return None;
    }
    let start = || -> mdns_sd::Result<Advertisement> {
        let info = service(web)?;
        let daemon = ServiceDaemon::new()?;
        let ad = Advertisement {
            daemon,
            name: info.get_fullname().to_owned(),
        };
        ad.daemon.disable_interface(IfKind::All)?;
        ad.daemon
            .enable_interface(IfKind::Addr((*web.ip()).into()))?;
        ad.daemon.register(info)?;
        Ok(ad)
    };
    start().map_err(|e| eprintln!("mDNS unavailable: {e}")).ok()
}

impl Drop for Advertisement {
    fn drop(&mut self) {
        if let Ok(done) = self.daemon.unregister(&self.name) {
            let _ = done.recv_timeout(Duration::from_millis(250));
        }
        let _ = self.daemon.shutdown();
    }
}

#[test]
fn announces_only_the_management_endpoint() {
    let web = "192.0.2.5:9443".parse().unwrap();
    let info = service(web).unwrap();
    assert_eq!(info.get_type(), "_tgtdock._tcp.local.");
    assert_eq!(info.get_addresses_v4(), [web.ip()].into());
    assert_eq!(info.get_port(), 9443);
    assert!(info.get_properties().is_empty());
    assert!(advertise("127.0.0.1:8326".parse().unwrap()).is_none());
}
