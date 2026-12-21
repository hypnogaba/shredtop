//! `probe.toml` configuration for shredtop.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use shred_ingest::RaceMode;
use std::net::Ipv4Addr;
use std::path::Path;

/// Top-level probe configuration.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ProbeConfig {
    #[serde(default)]
    pub sources: Vec<SourceEntry>,
    /// Optional list of program or account pubkeys (base58). When non-empty, only
    /// transactions whose static account keys include at least one of these pubkeys
    /// are included in lead-time statistics. Applies to shred-tier sources only;
    /// RPC-tier sources (rpc, geyser, jito-grpc) are always exempt.
    #[serde(default)]
    pub filter_programs: Vec<String>,
    /// How the shred race matches arrivals across sources.
    /// `"pairwise"` (default): each pair of sources over the shreds both delivered.
    /// `"all-sources"`: only shreds every shred source delivered (behaviour before 2.2.0).
    #[serde(default)]
    pub race_mode: RaceMode,
    /// Raw shred capture configuration. Omit to disable capture.
    #[serde(default)]
    pub capture: Option<CaptureConfig>,
    /// Prometheus metrics HTTP endpoint. Omit or set enabled=false to disable.
    #[serde(default)]
    pub metrics: MetricsConfig,
    /// Leader schedule filter for publisher IP stats. When enabled, only shreds
    /// whose source IP matches the scheduled slot leader are counted.
    /// Meaningful for turbine/unicast mode; relay IPs (DZ, Jito) will produce
    /// empty publisher_ips since relay IPs don't appear in the leader schedule.
    #[serde(default)]
    pub leader_filter: Option<LeaderFilterConfig>,
}

/// Configuration for leader-schedule-based publisher IP filtering.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct LeaderFilterConfig {
    /// Enable the filter. When false, the section is parsed but ignored.
    #[serde(default = "LeaderFilterConfig::default_enabled")]
    pub enabled: bool,
    /// Solana RPC URL used to fetch `getLeaderSchedule` and `getClusterNodes`.
    pub rpc_url: String,
    /// Optional RPC URL used exclusively for `getProgramAccounts` on the DZ
    /// serviceability program (resolves DZ overlay IPs → client/gossip IPs).
    /// Defaults to the public mainnet-beta RPC when absent.
    #[serde(default)]
    pub dz_rpc_url: Option<String>,
}

impl LeaderFilterConfig {
    fn default_enabled() -> bool {
        true
    }
}

/// Configuration for the optional Prometheus metrics HTTP endpoint.
/// When enabled, shredtop serves Prometheus text-format metrics at
/// `http://0.0.0.0:<port>/metrics`. Disabled by default.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct MetricsConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "MetricsConfig::default_port")]
    pub port: u16,
}

impl MetricsConfig {
    fn default_port() -> u16 {
        9090
    }
}

impl Default for MetricsConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            port: Self::default_port(),
        }
    }
}

/// Configuration for the always-on ring-buffer capture subsystem.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct CaptureConfig {
    /// Enable capture.
    #[serde(default = "CaptureConfig::default_enabled")]
    pub enabled: bool,
    /// Output formats: one or more of "pcap", "csv", "jsonl".
    /// Each format writes its own ring of files under `output_dir`.
    #[serde(default = "CaptureConfig::default_formats")]
    pub formats: Vec<String>,
    /// Maximum total disk space (MB) each format's ring may consume.
    /// Parallel to `formats`; index N applies to `formats[N]`.
    /// Missing entries fall back to 10 000 MB (10 GB).
    #[serde(default)]
    pub max_size_mb: Vec<u64>,
    /// Directory to write capture files into.
    #[serde(default = "CaptureConfig::default_output_dir")]
    pub output_dir: String,
    /// Rotate to a new file after this many megabytes.
    #[serde(default = "CaptureConfig::default_rotate_mb")]
    pub rotate_mb: u64,
}

impl CaptureConfig {
    fn default_enabled() -> bool {
        true
    }
    fn default_formats() -> Vec<String> {
        vec!["pcap".into()]
    }
    fn default_output_dir() -> String {
        "/var/log/shredtop-capture".into()
    }
    fn default_rotate_mb() -> u64 {
        500
    }

    /// Number of ring files to keep for format at `idx`.
    /// Derived from `max_size_mb[idx] / rotate_mb`, minimum 2.
    pub fn ring_files_for(&self, idx: usize) -> usize {
        let max = self.max_size_mb.get(idx).copied().unwrap_or(10_000);
        ((max / self.rotate_mb) as usize).max(2)
    }
}

impl Default for CaptureConfig {
    fn default() -> Self {
        Self {
            enabled: Self::default_enabled(),
            formats: Self::default_formats(),
            max_size_mb: vec![10_000],
            output_dir: Self::default_output_dir(),
            rotate_mb: Self::default_rotate_mb(),
        }
    }
}

/// One data source (shred feed or RPC endpoint).
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct SourceEntry {
    /// Human-readable name shown in the dashboard (e.g. "edge-solana-shreds", "jito-shredstream", "rpc")
    pub name: String,
    /// Source type. Valid values:
    ///   Shred-tier feeds:  "shred", "turbine", "unicast", "jito-grpc"
    ///   Baseline (RPC-tier): "rpc", "geyser", "shreder", "arpc", "thor", "jetstream"
    #[serde(rename = "type")]
    pub source_type: String,
    /// Multicast group IP (shred only)
    pub multicast_addr: Option<String>,
    /// UDP port (shred only; edge-solana-shreds=7733, jito-shredstream=20001)
    pub port: Option<u16>,
    /// Network interface for multicast (shred only, e.g. "doublezero1")
    pub interface: Option<String>,
    /// RPC endpoint URL (rpc or geyser)
    pub url: Option<String>,
    /// Authentication token sent as `x-token` header (geyser only)
    pub x_token: Option<String>,
    /// CPU core to pin receiver thread to (optional)
    pub pin_recv_core: Option<usize>,
    /// CPU core to pin decoder thread to (optional)
    pub pin_decode_core: Option<usize>,
    /// Only accept shreds with this version (bytes 77-78). Silently drops mismatches.
    /// Useful during forks or network upgrades. Omit to accept all versions.
    #[serde(default)]
    pub shred_version: Option<u16>,
    /// UDP port for DoubleZero heartbeat packets (shred only). Defaults to 5765.
    /// DZ sends heartbeats on the same multicast group but a separate port from
    /// shred data. Set this if the heartbeat port differs from the default.
    #[serde(default)]
    pub heartbeat_port: Option<u16>,
}

/// Default UDP ports, shared by `build_source` and the port check below.
pub const DEFAULT_SHRED_PORT: u16 = 20001;
pub const DEFAULT_TURBINE_PORT: u16 = 8002;
pub const DEFAULT_UNICAST_PORT: u16 = 6000;

/// DZ heartbeat port a `shred` source listens on when `heartbeat_port` is not
/// set and none is detected (see `spawn_heartbeat_listener`).
pub const DEFAULT_HEARTBEAT_PORT: u16 = 5765;

impl SourceEntry {
    /// The local addresses and ports this source binds, for the source types
    /// that listen on UDP (`shred`, `turbine`, `unicast`), each with a label
    /// for error messages. Empty for the others, and for a `shred` source whose
    /// group is missing or not an IPv4 address (`build_source` reports that).
    ///
    /// A `shred` source binds its group twice: on `port` for shreds and on the
    /// DZ heartbeat port. Without `heartbeat_port` the port is detected at
    /// start, so 5765, the fallback, is the best guess here.
    ///
    /// A `unicast` source binds `multicast_addr` (default `0.0.0.0`). A value
    /// that is not an IPv4 address is an error here: the receiver would fall
    /// back to `0.0.0.0` without a word.
    pub fn udp_binds(&self) -> Result<Vec<(&'static str, Ipv4Addr, u16)>> {
        Ok(match self.source_type.as_str() {
            "shred" => match self.multicast_addr.as_deref().and_then(|a| a.parse().ok()) {
                Some(group) => vec![
                    ("shred", group, self.port.unwrap_or(DEFAULT_SHRED_PORT)),
                    (
                        "shred heartbeat",
                        group,
                        self.heartbeat_port.unwrap_or(DEFAULT_HEARTBEAT_PORT),
                    ),
                ],
                None => Vec::new(),
            },
            "turbine" => vec![(
                "turbine",
                Ipv4Addr::UNSPECIFIED,
                self.port.unwrap_or(DEFAULT_TURBINE_PORT),
            )],
            "unicast" => {
                let addr = self.multicast_addr.as_deref().unwrap_or("0.0.0.0");
                let ip: Ipv4Addr = addr.parse().map_err(|_| {
                    anyhow::anyhow!(
                        "source '{}': multicast_addr '{}' is not an IPv4 address \
                         (for a unicast source it is the local IP to listen on)",
                        self.name,
                        addr
                    )
                })?;
                vec![("unicast", ip, self.port.unwrap_or(DEFAULT_UNICAST_PORT))]
            }
            _ => Vec::new(),
        })
    }
}

/// Refuse a config in which two UDP sources would share packets on one port.
///
/// A socket bound to `0.0.0.0:port` also receives multicast sent to that port,
/// so a `unicast` source on the default address, or a `turbine` source, next to
/// a `shred` source with the same port number (shreds or heartbeat) steals or
/// blocks that feed: one of them reports zero, or counts the other's packets
/// as its own. Two sources on the same address and port fight the same way.
/// Two `shred` sources may share a port: each binds its own multicast group,
/// and sockets bound to one group all get a copy.
pub fn check_udp_ports(sources: &[SourceEntry]) -> Result<()> {
    let mut bound: Vec<(&SourceEntry, &'static str, Ipv4Addr, u16)> = Vec::new();
    for s in sources {
        let binds = s.udp_binds()?;
        for &(what, ip, port) in &binds {
            for &(other, other_what, other_ip, other_port) in &bound {
                if other_port != port || (s.source_type == "shred" && other.source_type == "shred")
                {
                    continue;
                }
                if ip.is_unspecified() || other_ip.is_unspecified() || ip == other_ip {
                    let hint = if s.source_type == "unicast" || other.source_type == "unicast" {
                        "Use a different port, or set multicast_addr on the unicast source \
                         to the local IP the relay sends to."
                    } else {
                        "Use a different port."
                    };
                    anyhow::bail!(
                        "sources '{}' ({} on {}:{}) and '{}' ({} on {}:{}) share UDP port {}, \
                         so one of them would get the other's packets or none. {}",
                        other.name,
                        other_what,
                        other_ip,
                        other_port,
                        s.name,
                        what,
                        ip,
                        port,
                        port,
                        hint
                    );
                }
            }
        }
        bound.extend(
            binds
                .into_iter()
                .map(|(what, ip, port)| (s, what, ip, port)),
        );
    }
    Ok(())
}

impl ProbeConfig {
    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("failed to read config file: {}", path.display()))?;
        let cfg: Self = toml::from_str(&text)
            .with_context(|| format!("failed to parse config file: {}", path.display()))?;
        Ok(cfg)
    }

    /// Returns a default config that matches the standard DoubleZero + RPC setup.
    pub fn default_example() -> Self {
        Self {
            filter_programs: Vec::new(),
            race_mode: RaceMode::default(),
            capture: None,
            metrics: MetricsConfig::default(),
            leader_filter: None,
            sources: vec![
                SourceEntry {
                    name: "edge-solana-shreds".into(),
                    source_type: "shred".into(),
                    multicast_addr: Some("233.84.178.1".into()),
                    port: Some(7733),
                    interface: Some("doublezero1".into()),
                    url: None,
                    x_token: None,
                    pin_recv_core: None,
                    pin_decode_core: None,
                    shred_version: None,
                    heartbeat_port: None,
                },
                SourceEntry {
                    name: "jito-shredstream".into(),
                    source_type: "shred".into(),
                    multicast_addr: Some("233.84.178.2".into()),
                    port: Some(20001),
                    interface: Some("doublezero1".into()),
                    url: None,
                    x_token: None,
                    pin_recv_core: None,
                    pin_decode_core: None,
                    shred_version: None,
                    heartbeat_port: None,
                },
                SourceEntry {
                    name: "rpc".into(),
                    source_type: "rpc".into(),
                    multicast_addr: None,
                    port: None,
                    interface: None,
                    url: Some("http://127.0.0.1:8899".into()),
                    x_token: None,
                    pin_recv_core: None,
                    pin_decode_core: None,
                    shred_version: None,
                    heartbeat_port: None,
                },
            ],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn race_mode_defaults_to_pairwise() {
        let cfg: ProbeConfig = toml::from_str("").unwrap();
        assert_eq!(cfg.race_mode, RaceMode::Pairwise);
    }

    #[test]
    fn race_mode_all_sources_parses() {
        let cfg: ProbeConfig = toml::from_str(r#"race_mode = "all-sources""#).unwrap();
        assert_eq!(cfg.race_mode, RaceMode::AllSources);
        assert!(toml::from_str::<ProbeConfig>(r#"race_mode = "all""#).is_err());
    }

    #[test]
    fn race_mode_survives_a_written_config() {
        // `discover` and `init` write configs with toml::to_string_pretty. The
        // key must land at the top level, not inside the last [[sources]] table.
        let mut cfg = ProbeConfig::default_example();
        cfg.race_mode = RaceMode::AllSources;
        let text = toml::to_string_pretty(&cfg).unwrap();
        let back: ProbeConfig = toml::from_str(&text).unwrap();
        assert_eq!(back.race_mode, RaceMode::AllSources, "{text}");
        assert_eq!(back.sources.len(), 3);
    }

    fn src(name: &str, kind: &str, addr: Option<&str>, port: Option<u16>) -> SourceEntry {
        SourceEntry {
            name: name.into(),
            source_type: kind.into(),
            multicast_addr: addr.map(Into::into),
            port,
            interface: None,
            url: None,
            x_token: None,
            pin_recv_core: None,
            pin_decode_core: None,
            shred_version: None,
            heartbeat_port: None,
        }
    }

    #[test]
    fn default_example_passes_the_port_check() {
        check_udp_ports(&ProbeConfig::default_example().sources).unwrap();
    }

    #[test]
    fn unicast_on_any_address_cannot_share_a_shred_port() {
        let shred = src("dz", "shred", Some("233.84.178.1"), Some(7733));
        let relay = src("relay", "unicast", None, Some(7733));
        // Either order: the check must not depend on which source binds first.
        for sources in [
            vec![shred.clone(), relay.clone()],
            vec![relay.clone(), shred.clone()],
        ] {
            let err = check_udp_ports(&sources).unwrap_err().to_string();
            assert!(err.contains("share UDP port 7733"), "{err}");
        }
        // Explicit 0.0.0.0 is the same bind as the default.
        let relay_any = src("relay", "unicast", Some("0.0.0.0"), Some(7733));
        assert!(check_udp_ports(&[shred.clone(), relay_any]).is_err());
        // The shred default port counts too.
        let shred_default = src("dz", "shred", Some("233.84.178.1"), None);
        let relay_20001 = src("relay", "unicast", None, Some(20001));
        assert!(check_udp_ports(&[shred_default, relay_20001]).is_err());
    }

    #[test]
    fn unicast_on_a_local_ip_may_share_a_shred_port() {
        let shred = src("dz", "shred", Some("233.84.178.1"), Some(7733));
        let relay = src("relay", "unicast", Some("10.0.0.5"), Some(7733));
        check_udp_ports(&[shred, relay]).unwrap();
    }

    #[test]
    fn turbine_cannot_share_a_shred_or_unicast_port() {
        let turbine = src("tvu", "turbine", None, Some(7733));
        let shred = src("dz", "shred", Some("233.84.178.1"), Some(7733));
        let relay = src("relay", "unicast", Some("10.0.0.5"), Some(7733));
        assert!(check_udp_ports(&[shred, turbine.clone()]).is_err());
        assert!(check_udp_ports(&[turbine, relay]).is_err());
    }

    #[test]
    fn two_unicast_sources_on_one_address_and_port_are_refused() {
        let a = src("a", "unicast", Some("10.0.0.5"), Some(6000));
        let b = src("b", "unicast", Some("10.0.0.5"), None);
        assert!(check_udp_ports(&[a.clone(), b]).is_err());
        let c = src("c", "unicast", Some("10.0.0.6"), Some(6000));
        check_udp_ports(&[a, c]).unwrap();
    }

    #[test]
    fn two_shred_sources_may_share_a_port() {
        let a = src("a", "shred", Some("233.84.178.1"), Some(7733));
        let b = src("b", "shred", Some("233.84.178.2"), Some(7733));
        check_udp_ports(&[a, b]).unwrap();
    }

    #[test]
    fn non_udp_sources_and_other_ports_are_ignored() {
        let shred = src("dz", "shred", Some("233.84.178.1"), Some(7733));
        let relay = src("relay", "unicast", None, Some(7734));
        let rpc = src("rpc", "rpc", None, Some(7733));
        check_udp_ports(&[shred, relay, rpc]).unwrap();
    }

    #[test]
    fn unicast_address_typo_is_an_error() {
        let relay = src("relay", "unicast", Some("10.0.0.256"), Some(6000));
        let err = check_udp_ports(&[relay]).unwrap_err().to_string();
        assert!(err.contains("not an IPv4 address"), "{err}");
    }

    #[test]
    fn heartbeat_port_counts_as_a_shred_bind() {
        let shred = src("dz", "shred", Some("233.84.178.1"), Some(7733));
        let relay = src("relay", "unicast", None, Some(DEFAULT_HEARTBEAT_PORT));
        let err = check_udp_ports(&[shred.clone(), relay])
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("shred heartbeat on 233.84.178.1:5765"),
            "{err}"
        );
        let mut custom = shred.clone();
        custom.heartbeat_port = Some(5800);
        let turbine = src("tvu", "turbine", None, Some(5800));
        assert!(check_udp_ports(&[custom.clone(), turbine]).is_err());
        let relay_5765 = src("relay", "unicast", None, Some(DEFAULT_HEARTBEAT_PORT));
        check_udp_ports(&[custom, relay_5765]).unwrap();
    }

    #[test]
    fn hint_names_the_unicast_fix_only_when_a_unicast_source_is_involved() {
        let shred = src("dz", "shred", Some("233.84.178.1"), Some(7733));
        let turbine = src("tvu", "turbine", None, Some(7733));
        let err = check_udp_ports(&[shred.clone(), turbine])
            .unwrap_err()
            .to_string();
        assert!(err.ends_with("Use a different port."), "{err}");
        let relay = src("relay", "unicast", None, Some(7733));
        let err = check_udp_ports(&[shred, relay]).unwrap_err().to_string();
        assert!(
            err.contains("set multicast_addr on the unicast source"),
            "{err}"
        );
    }
}
