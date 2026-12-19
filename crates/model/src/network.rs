//! Port forwarding is always from IPv4 loopback on the host to a NAT guest.
use super::{Invalid, Machine};
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, fmt, str::FromStr};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Transport {
    Tcp,
    Udp,
}

impl fmt::Display for Transport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Tcp => "tcp",
            Self::Udp => "udp",
        })
    }
}

impl FromStr for Transport {
    type Err = Invalid;

    fn from_str(protocol: &str) -> Result<Self, Self::Err> {
        if protocol.eq_ignore_ascii_case("tcp") {
            Ok(Self::Tcp)
        } else if protocol.eq_ignore_ascii_case("udp") {
            Ok(Self::Udp)
        } else {
            Err(Invalid::ForwardFormat)
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Forward {
    pub protocol: Transport,
    pub host_port: u16,
    pub guest_port: u16,
}

impl Forward {
    pub const MAX_RULES: usize = 32;

    pub fn validate(&self) -> Result<(), Invalid> {
        if self.host_port < 1024 || self.guest_port == 0 {
            return Err(Invalid::ForwardPorts);
        }
        Ok(())
    }
}

impl FromStr for Forward {
    type Err = Invalid;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        fn port(input: &str) -> Result<u16, Invalid> {
            if input.is_empty() || !input.bytes().all(|b| b.is_ascii_digit()) {
                return Err(Invalid::ForwardFormat);
            }
            input.parse().map_err(|_| Invalid::ForwardPorts)
        }
        let (protocol, ports) = input.split_once(':').ok_or(Invalid::ForwardFormat)?;
        let (host, guest) = ports.split_once(':').ok_or(Invalid::ForwardFormat)?;
        let rule = Self { protocol: protocol.parse()?, host_port: port(host)?, guest_port: port(guest)? };
        rule.validate()?;
        Ok(rule)
    }
}

impl fmt::Display for Forward {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}:{}", self.protocol, self.host_port, self.guest_port)
    }
}

impl Machine {
    /// Rules can be staged while disconnected. Conflicts still matter when NAT is enabled later.
    pub fn validate_forwards(&self) -> Result<(), Invalid> {
        if self.forwards.len() > Forward::MAX_RULES {
            return Err(Invalid::ForwardLimit);
        }
        let mut listeners = HashSet::new();
        for rule in &self.forwards {
            rule.validate()?;
            if !listeners.insert((rule.protocol, rule.host_port)) {
                return Err(Invalid::ForwardConflict(rule.protocol, rule.host_port));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{Forward, Transport};

    #[test]
    fn accepts_only_protocol_and_numeric_ports() {
        for input in [
            "",
            "tcp",
            "udp:1234",
            "tcp:0:1",
            "tcp:80:8080",
            "udp:1023:2",
            "udp:1234:0",
            "tcp:65536:80",
            "tcp:1024:65536",
            "tcp:+1234:80",
            "tcp:2222:22,hostfwd=x",
            "tcp:127.0.0.1:2222:22",
            "sctp:2222:22",
            "tcp: 2222:22",
        ] {
            assert!(input.parse::<Forward>().is_err(), "accepted {input}");
        }
        let tcp: Forward = "TCP:1024:1".parse().unwrap();
        assert_eq!(tcp.protocol, Transport::Tcp);
        assert_eq!(tcp.to_string(), "tcp:1024:1");
        assert_eq!("udp:65535:65535".parse::<Forward>().unwrap().to_string(), "udp:65535:65535");
    }
}
