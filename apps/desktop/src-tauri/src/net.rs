//! Определение сетевых адресов компьютера, по которым телефоны могут достучаться до сервера.

use serde::Serialize;
use std::net::{IpAddr, Ipv4Addr};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NetAddress {
    pub iface: String,
    pub ip: String,
    pub url: String,
}

/// IPv4-адреса компьютера, самый вероятный адрес Wi‑Fi сети — первым.
pub fn addresses(port: u16) -> Vec<NetAddress> {
    let mut list: Vec<(i32, String, Ipv4Addr)> = local_ip_address::list_afinet_netifas()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(iface, ip)| match ip {
            IpAddr::V4(v4) if !v4.is_loopback() && !v4.is_link_local() => Some((iface, v4)),
            _ => None,
        })
        .map(|(iface, ip)| (score(&iface, ip), iface, ip))
        .collect();

    list.sort_by(|a, b| b.0.cmp(&a.0).then(a.2.cmp(&b.2)));
    list.dedup_by(|a, b| a.2 == b.2);

    list.into_iter()
        .map(|(_, iface, ip)| NetAddress {
            url: format!("http://{ip}:{port}"),
            ip: ip.to_string(),
            iface,
        })
        .collect()
}

/// Чем выше балл, тем вероятнее, что это адрес в локальной сети класса.
fn score(iface: &str, ip: Ipv4Addr) -> i32 {
    let name = iface.to_lowercase();
    let mut s = 0;

    let [a, b, ..] = ip.octets();
    if a == 192 && b == 168 {
        s += 30;
    } else if a == 10 || (a == 172 && (16..=31).contains(&b)) {
        s += 20;
    } else if a == 100 && (64..=127).contains(&b) {
        s -= 30; // CGNAT: Tailscale и подобные VPN
    }

    // macOS: en0 — обычно Wi‑Fi; Windows: «Wi‑Fi», «Беспроводная сеть».
    if name == "en0" || name.contains("wi-fi") || name.contains("wlan") || name.contains("беспровод") {
        s += 15;
    }
    if name.contains("hotspot") || name.contains("local area connection*") {
        s += 10; // мобильный хот-спот Windows
    }

    const VIRTUAL: [&str; 12] = [
        "utun", "docker", "vboxnet", "vmnet", "virtualbox", "vethernet", "hyper-v", "vmware",
        "zerotier", "tailscale", "bridge", "awdl",
    ];
    if VIRTUAL.iter().any(|v| name.contains(v)) {
        s -= 50;
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wifi_beats_virtual_and_vpn() {
        let wifi = score("en0", Ipv4Addr::new(192, 168, 1, 10));
        assert!(wifi > score("utun3", Ipv4Addr::new(10, 8, 0, 2)));
        assert!(wifi > score("Tailscale", Ipv4Addr::new(100, 101, 1, 1)));
        assert!(wifi > score("vEthernet (WSL)", Ipv4Addr::new(172, 20, 0, 1)));
        assert!(score("Wi-Fi", Ipv4Addr::new(10, 0, 0, 5)) > score("docker0", Ipv4Addr::new(172, 17, 0, 1)));
    }

    #[test]
    fn lists_real_addresses() {
        for a in addresses(8765) {
            println!("{} {} {}", a.iface, a.ip, a.url);
        }
    }
}
