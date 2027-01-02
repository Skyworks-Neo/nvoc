//! The public skyw-bench/v1 wire format. Keep host-local diagnostics out of
//! these types, including when re-submitting a previously saved run.

use anyhow::{Result, ensure};
use serde::{Deserialize, Deserializer, Serialize};
use sha2::{Digest, Sha256};

pub const SCHEMA: &str = "skyw-bench/v1";
pub const MAX_SUBMISSION_BYTES: usize = 2048;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Submission {
    #[serde(flatten)]
    pub payload: Payload,
    pub challenge: String,
    pub pow_nonce: u64,
    pub canary_digest: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Payload {
    pub schema: String,
    pub client: Client,
    pub gpu: GPU,
    pub unlock: Unlock,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub oc: Option<OC>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bench: Option<Bench>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Client {
    pub tool: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub ver: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub unlocker_ver: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub os: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub nick: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct GPU {
    pub pci_id: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub subsys_id: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub arch: String,
    #[serde(
        deserialize_with = "read_model",
        skip_serializing_if = "String::is_empty"
    )]
    pub name: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub vbios: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub driver: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Unlock {
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub evidence: Option<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub pmc_boot_0: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub feat_plm: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub ss0: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub ss1: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub readout1: String,
    pub bar1_mib: i32,
    pub stock_tpc: i32,
    pub active_tpc: i32,
    pub die_tpc: i32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct OC {
    pub tuned_by: String,
    pub power_limit_w: Option<i32>,
    pub core_offset_mhz: Option<i32>,
    pub mem_offset_mhz: Option<i32>,
    pub volt_offset_uv: Option<i32>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub vf_curve_mhz_mv: Vec<[i32; 2]>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Bench {
    pub suite: String,
    pub matrix_n: usize,
    pub iters: u32,
    pub fp16_tflops: f64,
    pub bf16_tflops: f64,
    pub tf32_tflops: f64,
    pub fp32_tflops: f64,
    pub clock_med_mhz: u32,
    pub clock_max_mhz: u32,
    pub power_med_w: f64,
    pub power_max_w: f64,
    pub temp_max_c: u32,
    pub rel_err: f64,
    #[serde(skip_serializing_if = "is_zero")]
    pub sdc_errors: u64,
}

fn is_zero(value: &u64) -> bool {
    *value == 0
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Challenge {
    pub challenge: String,
    pub seed_hex: String,
    pub difficulty: u32,
    #[serde(default)]
    pub expires_at: i64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Receipt {
    pub id: String,
    pub url: String,
    pub tier: String,
    #[serde(default)]
    pub reason: String,
    #[serde(default)]
    pub deduped: bool,
}

fn read_model<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    String::deserialize(d).map(|name| public_model(&name))
}

fn decimal(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

fn valid_mem_size(s: &str) -> bool {
    let digits = s
        .strip_suffix("GB")
        .or_else(|| s.strip_suffix('G'))
        .unwrap_or("");
    (1..=3).contains(&digits.len()) && decimal(digits)
}

fn valid_dc_sku(s: &str) -> bool {
    let mut parts = s.split('-');
    let Some(base) = parts.next() else {
        return false;
    };
    if !matches!(
        base,
        "A2" | "A10"
            | "A10G"
            | "A10M"
            | "A16"
            | "A30"
            | "A40"
            | "A100"
            | "A800"
            | "H20"
            | "H100"
            | "H200"
            | "H800"
            | "GH200"
            | "B100"
            | "B200"
            | "B300"
            | "GB200"
            | "GB300"
            | "P4"
            | "P40"
            | "P100"
            | "V100"
            | "V100S"
            | "T4"
            | "L4"
            | "L20"
            | "L40"
            | "L40S"
    ) {
        return false;
    }
    parts.all(|seg| {
        matches!(
            seg,
            "PCIE"
                | "SXM"
                | "SXM2"
                | "SXM3"
                | "SXM4"
                | "SXM5"
                | "SXM6"
                | "NVL"
                | "NVL16"
                | "HBM2"
                | "HBM2E"
                | "HBM3"
                | "HBM3E"
                | "3E"
                | "FHHL"
                | "MEZZ"
        ) || valid_mem_size(seg)
    })
}

/// Accept a contiguous product name only. In particular, never pass through
/// arbitrary alphanumerics or isolated numbers from a diagnostic suffix.
pub fn public_model(raw: &str) -> String {
    let words: Vec<_> = raw.split_whitespace().collect();
    let upper: Vec<_> = words.iter().map(|s| s.to_ascii_uppercase()).collect();
    let word = |i: usize| upper.get(i).map_or("", String::as_str);
    for start in 0..words.len() {
        let mut i = start;
        if word(i) == "NVIDIA" {
            i += 1;
        }
        if matches!(word(i), "GEFORCE" | "TESLA") || (word(i) == "QUADRO" && word(i + 1) == "RTX") {
            i += 1;
        }
        let family = word(i);
        let sku = word(i + 1);
        match family {
            "RTX" if sku == "PRO" => {
                let raw_num = word(i + 2);
                let number = raw_num.strip_suffix('D').unwrap_or(raw_num);
                if !(2..=4).contains(&number.len()) || !decimal(number) {
                    continue;
                }
                i += 3;
            }
            "RTX" | "GTX" | "GT" | "QUADRO" | "CMP" => {
                let number = sku.strip_suffix("HX").unwrap_or(sku);
                let number = number.strip_suffix('D').unwrap_or(number);
                let number = number
                    .strip_prefix(['A', 'K', 'M', 'P', 'T'])
                    .unwrap_or(number);
                if !(2..=4).contains(&number.len()) || !decimal(number) {
                    continue;
                }
                i += 2;
            }
            "TITAN" if matches!(sku, "X" | "XP" | "RTX" | "V") => i += 2,
            tok if i > start && valid_dc_sku(tok) => {
                i += 1;
            }
            _ => continue,
        }
        loop {
            let w = word(i);
            if matches!(
                w,
                "TI" | "SUPER"
                    | "D"
                    | "V2"
                    | "PASCAL"
                    | "ADA"
                    | "BLACKWELL"
                    | "GENERATION"
                    | "PCIE"
                    | "NVL"
                    | "NVL16"
                    | "HBM2"
                    | "HBM2E"
                    | "HBM3"
                    | "HBM3E"
                    | "SXM2"
                    | "SXM4"
                    | "SXM5"
                    | "SXM6"
                    | "AC"
                    | "MAX-Q"
                    | "WORKSTATION"
                    | "SERVER"
                    | "EDITION"
                    | "EMBEDDED"
            ) || valid_mem_size(w)
            {
                i += 1;
            } else {
                break;
            }
        }
        if word(i) == "LAPTOP" && word(i + 1) == "GPU" {
            i += 2;
        }
        let name = words[start..i].join(" ");
        if name.len() <= 80 {
            return name;
        }
    }
    String::new()
}

fn canonical(s: &str) -> String {
    s.trim().to_ascii_lowercase()
}

/// Rust's fixed precision formatter, like Go's %.2f, rounds exact halfway
/// cases to even. Multiplying by 100 before rounding would double-round.
pub fn fmt_2dp(x: f64) -> String {
    format!("{x:.2}")
}

pub fn canonical_fingerprint(p: &Payload) -> String {
    let g = &p.gpu;
    let u = &p.unlock;
    let empty = Bench::default();
    let b = p.bench.as_ref().unwrap_or(&empty);
    let identity = [
        SCHEMA,
        &g.pci_id,
        &g.subsys_id,
        &g.vbios,
        &g.driver,
        &u.status,
        &u.feat_plm,
        &u.ss0,
        &u.ss1,
        &u.readout1,
    ]
    .map(canonical)
    .join("|");
    format!(
        "{identity}|{}|{}|{}|{}|{}|{}|{}|{}",
        u.stock_tpc,
        u.active_tpc,
        fmt_2dp(b.fp16_tflops),
        fmt_2dp(b.bf16_tflops),
        fmt_2dp(b.tf32_tflops),
        fmt_2dp(b.fp32_tflops),
        b.clock_med_mhz,
        fmt_2dp(b.power_med_w)
    )
}

fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(2 * bytes.len());
    for &byte in bytes {
        out.push(DIGITS[usize::from(byte >> 4)] as char);
        out.push(DIGITS[usize::from(byte & 15)] as char);
    }
    out
}

pub fn fingerprint_hex(p: &Payload) -> String {
    hex(&Sha256::digest(canonical_fingerprint(p)))
}

pub fn compute_canary(seed_hex: &str, pci_id: &str) -> Result<String> {
    ensure!(
        hex_digits(seed_hex, 32),
        "expected a 16-byte hex challenge seed"
    );
    let mut seed = [0u8; 16];
    for (i, byte) in seed.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&seed_hex[2 * i..2 * i + 2], 16)?;
    }
    let pci_id = canonical(pci_id);
    let mut v = [0i32; 64];
    for (chunk, tag) in v
        .as_chunks_mut::<16>()
        .0
        .iter_mut()
        .zip(["A", "B", "C", "D"])
    {
        let bytes = Sha256::new()
            .chain_update(seed)
            .chain_update(format!(":{pci_id}:{tag}"))
            .finalize();
        for (element, pair) in chunk.iter_mut().zip(bytes.as_chunks::<2>().0) {
            // Signed remainder, including negative values, just as in Go.
            *element = i32::from(i16::from_le_bytes(*pair)) % 251;
        }
    }
    let mut result = Sha256::new();
    for i in 0..4 {
        for j in 0..4 {
            let sum: i32 = (0..8).map(|k| v[i * 8 + k] * v[32 + k * 4 + j]).sum();
            result.update(sum.to_le_bytes());
        }
    }
    Ok(hex(&result.finalize()[..8]))
}

const MAX_POW_DIFFICULTY: u32 = 24;

pub fn solve_pow(challenge: &Challenge, fingerprint_hex: &str) -> Result<u64> {
    ensure!(
        (1..=MAX_POW_DIFFICULTY).contains(&challenge.difficulty),
        "unsupported proof difficulty"
    );
    let prefix = Sha256::new().chain_update(format!("{}:{fingerprint_hex}:", challenge.challenge));
    for nonce in 0..=u64::MAX {
        let hash = prefix.clone().chain_update(nonce.to_string()).finalize();
        let top = u32::from_be_bytes([hash[0], hash[1], hash[2], hash[3]]);
        if top.leading_zeros() >= challenge.difficulty {
            return Ok(nonce);
        }
    }
    anyhow::bail!("proof nonce exhausted")
}

fn hex_digits(s: &str, n: usize) -> bool {
    s.len() == n && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn token(s: &str) -> bool {
    s.len() <= 32
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.+-".contains(&b))
}

pub fn valid_vbios(value: &str) -> bool {
    value.split('.').count() == 5 && value.split('.').all(|x| hex_digits(x, 2))
}

pub fn valid_driver(value: &str) -> bool {
    (2..=4).contains(&value.split('.').count())
        && value.split('.').all(|x| x.len() <= 5 && decimal(x))
}

pub fn normalize_payload(p: &mut Payload) {
    p.client.tool = p.client.tool.trim().to_owned();
    p.client.ver = p.client.ver.trim().to_owned();
    p.client.unlocker_ver = p.client.unlocker_ver.trim().to_owned();
    p.client.os = p.client.os.trim().to_owned();
    p.client.nick = p.client.nick.trim().to_owned();
    p.gpu.pci_id = canonical(&p.gpu.pci_id);
    p.gpu.subsys_id = canonical(&p.gpu.subsys_id);
    p.gpu.arch = canonical(&p.gpu.arch);
    p.gpu.name = public_model(&p.gpu.name);
    p.gpu.vbios = canonical(&p.gpu.vbios);
    p.gpu.driver = p.gpu.driver.trim().to_owned();
    p.unlock.status = canonical(&p.unlock.status);
    p.unlock.evidence = p
        .unlock
        .evidence
        .take()
        .map(|s| canonical(&s))
        .filter(|s| !s.is_empty());
    p.unlock.pmc_boot_0 = canonical(&p.unlock.pmc_boot_0);
    p.unlock.feat_plm = canonical(&p.unlock.feat_plm);
    p.unlock.ss0 = canonical(&p.unlock.ss0);
    p.unlock.ss1 = canonical(&p.unlock.ss1);
    p.unlock.readout1 = canonical(&p.unlock.readout1);
    if let Some(oc) = &mut p.oc {
        oc.tuned_by = oc.tuned_by.trim().to_owned();
    }
}

pub fn validate_challenge(c: &Challenge, now_unix: i64) -> Result<()> {
    ensure!(
        !c.challenge.is_empty()
            && c.challenge.len() <= 256
            && c.challenge
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b)),
        "invalid challenge token"
    );
    ensure!(
        hex_digits(&c.seed_hex, 32),
        "expected a 16-byte hex challenge seed"
    );
    ensure!(
        (1..=MAX_POW_DIFFICULTY).contains(&c.difficulty),
        "unsupported proof difficulty"
    );
    ensure!(c.expires_at > now_unix, "challenge expired");
    Ok(())
}

/// Check the public contract before requesting a challenge and again before
/// encoding. The gpu-bench hub is authoritative for cross-field physics,
/// register consistency, and quarantine decisions for `status = "unlocked"`.
pub fn validate_payload(p: &Payload) -> Result<()> {
    let c = &p.client;
    let g = &p.gpu;
    let u = &p.unlock;
    ensure!(p.schema == SCHEMA, "expected {SCHEMA}");
    ensure!(
        !c.tool.is_empty()
            && [&c.tool, &c.ver, &c.unlocker_ver, &c.os, &g.arch]
                .into_iter()
                .all(|v| token(v)),
        "invalid client metadata or GPU architecture"
    );
    ensure!(
        c.nick.len() <= 24
            && c.nick
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b)),
        "nickname must be at most 24 ASCII letters, digits, underscores, dots or hyphens"
    );
    ensure!(
        canonical(&g.pci_id)
            .strip_prefix("10de:")
            .is_some_and(|s| hex_digits(s, 4)),
        "expected an NVIDIA PCI ID (10de:xxxx)"
    );
    ensure!(
        g.subsys_id.is_empty()
            || g.subsys_id
                .trim()
                .split_once(':')
                .is_some_and(|(v, d)| hex_digits(v, 4) && hex_digits(d, 4)),
        "invalid subsystem ID"
    );
    ensure!(g.name == public_model(&g.name), "invalid public GPU model");
    ensure!(
        g.vbios.is_empty() || valid_vbios(&g.vbios),
        "invalid VBIOS version"
    );
    ensure!(
        g.driver.is_empty() || valid_driver(&g.driver),
        "invalid driver version"
    );
    ensure!(
        matches!(
            u.status.as_str(),
            "unlocked" | "locked" | "partial" | "unknown"
        ),
        "invalid unlock status"
    );
    ensure!(
        u.status != "unlocked" || !crate::unlock::is_blackwell(g),
        "Blackwell unlock is unsupported"
    );
    ensure!(
        matches!(
            u.evidence.as_deref(),
            None | Some("register_verified" | "compute_verified")
        ),
        "invalid unlock evidence"
    );
    for reg in [&u.pmc_boot_0, &u.feat_plm, &u.ss0, &u.ss1, &u.readout1] {
        ensure!(
            reg.is_empty()
                || canonical(reg)
                    .strip_prefix("0x")
                    .is_some_and(|s| hex_digits(s, 8)),
            "invalid register value"
        );
    }
    ensure!(
        [u.stock_tpc, u.active_tpc, u.die_tpc, u.bar1_mib]
            .into_iter()
            .all(|v| v >= 0),
        "negative TPC count or BAR1 size"
    );
    if let Some(oc) = &p.oc {
        ensure!(
            token(&oc.tuned_by) && oc.vf_curve_mhz_mv.len() <= 12,
            "invalid OC metadata or more than 12 V/F points"
        );
    }
    if let Some(b) = &p.bench {
        ensure!(
            b.suite == "gemm4k_v1" && b.matrix_n == 4096 && (1..=100000).contains(&b.iters),
            "invalid gemm4k_v1 parameters"
        );
        ensure!(
            [
                b.fp16_tflops,
                b.bf16_tflops,
                b.tf32_tflops,
                b.fp32_tflops,
                b.power_med_w,
                b.power_max_w,
                b.rel_err
            ]
            .into_iter()
            .all(|v| v.is_finite() && v >= 0.0),
            "invalid benchmark measurement"
        );
    }
    Ok(())
}

pub fn encode_submission_bytes(s: &Submission) -> Result<Vec<u8>> {
    validate_payload(&s.payload)?;
    if let Some(b) = &s.payload.bench {
        ensure!(
            b.sdc_errors == 0,
            "GEMM integrity failure ({} SDC errors)",
            b.sdc_errors
        );
    }
    let bytes = serde_json::to_vec(s)?;
    ensure!(
        bytes.len() <= MAX_SUBMISSION_BYTES,
        "submission exceeds {MAX_SUBMISSION_BYTES} bytes"
    );
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Payload {
        serde_json::from_str(r#"{
            "schema":"skyw-bench/v1",
            "client":{"tool":"nvbench","ver":"0.3.1-alpha.1","nick":"optional_ascii_24"},
            "gpu":{"pci_id":"10de:2216","subsys_id":"196e:138b","arch":"ga102",
                   "name":"NVIDIA GeForce RTX 3080","vbios":"94.02.71.40.8a","driver":"621.40"},
            "unlock":{"status":"unlocked","pmc_boot_0":"0x172000a1","feat_plm":"0xffffffff",
                      "ss0":"0x88888888","ss1":"0x00000008","readout1":"0x00000000",
                      "bar1_mib":16384,"stock_tpc":34,"active_tpc":34,"die_tpc":42},
            "bench":{"suite":"gemm4k_v1","matrix_n":4096,"iters":400,
                     "fp16_tflops":134.82,"bf16_tflops":133.90,"tf32_tflops":67.45,"fp32_tflops":33.95,
                     "clock_med_mhz":1995,"clock_max_mhz":2040,"power_med_w":348.5,
                     "power_max_w":366.0,"temp_max_c":71,"rel_err":0.0142}
        }"#).unwrap()
    }

    #[test]
    fn go_fingerprint_vectors() {
        let mut p = sample();
        p.gpu.pci_id = " 10DE:2216 ".into();
        p.unlock.feat_plm = "0xFFFFFFFF".into();
        assert_eq!(
            canonical_fingerprint(&p),
            "skyw-bench/v1|10de:2216|196e:138b|94.02.71.40.8a|621.40|unlocked|0xffffffff|0x88888888|0x00000008|0x00000000|34|34|134.82|133.90|67.45|33.95|1995|348.50"
        );
        assert_eq!(
            fingerprint_hex(&p),
            "50ef24197a59114ea1607af4c850adbff18c2a57a670f0b5ad6a0418aa92f757"
        );
        p.bench = None;
        p.gpu.driver.clear();
        let canonical = canonical_fingerprint(&p);
        assert!(canonical.contains("8a||unlocked"));
        assert!(canonical.ends_with("|0.00|0.00|0.00|0.00|0|0.00"));
    }

    #[test]
    fn precision_matches_go_ties_to_even() {
        assert_eq!(fmt_2dp(1.125), "1.12");
        assert_eq!(fmt_2dp(1.375), "1.38");
        assert_eq!(fmt_2dp(-1.125), "-1.12");
        assert_eq!(fmt_2dp(2.675), "2.67"); // binary value just below the tie
    }

    #[test]
    fn go_canary_vector_and_invalid_seeds() {
        let seed = "000102030405060708090a0b0c0d0e0f";
        for pci in ["10de:2216", " 10DE:2216 "] {
            assert_eq!(compute_canary(seed, pci).unwrap(), "b6d934683c8e2248");
        }
        for bad in [
            "",
            "01",
            "000102030405060708090a0b0c0d0ezz",
            "😃😃😃😃😃😃😃😃",
        ] {
            assert!(compute_canary(bad, "10de:2216").is_err());
        }
    }

    #[test]
    fn proof_checks_high_bits_across_byte_boundary() {
        let mut challenge = Challenge {
            challenge: "test".into(),
            difficulty: 10,
            ..Default::default()
        };
        let nonce = solve_pow(&challenge, "abc").unwrap();
        let digest = Sha256::digest(format!("test:abc:{nonce}"));
        assert_eq!(digest[0], 0);
        assert_eq!(digest[1] & 0xc0, 0);
        for difficulty in [0, 257] {
            challenge.difficulty = difficulty;
            assert!(solve_pow(&challenge, "abc").is_err());
        }
    }

    #[test]
    fn only_a_recognizable_model_survives() {
        let name = "NVIDIA GeForce RTX 4070 Ti SUPER";
        for private in [
            "host01",
            "GPU-9abf3400-ad3c-4d80-aeb5-a4d6f7a539ed",
            "S/N 1029384756",
            "serial 1234",
            r"C:\Windows\System32\nvcuda.dll",
            "/home/alice/nvidia/libcuda.so.1",
        ] {
            assert_eq!(public_model(private), "");
            assert_eq!(public_model(&format!("{private} {name} {private}")), name);
        }
        assert_eq!(
            public_model("GeForce RTX 3070 Laptop GPU"),
            "GeForce RTX 3070 Laptop GPU"
        );
        for (input, want) in [
            ("NVIDIA A100-SXM4-40GB", "NVIDIA A100-SXM4-40GB"),
            ("NVIDIA Tesla V100-SXM2-16GB", "NVIDIA Tesla V100-SXM2-16GB"),
            ("NVIDIA H100 80GB HBM3", "NVIDIA H100 80GB HBM3"),
            ("NVIDIA H200 NVL", "NVIDIA H200 NVL"),
            ("NVIDIA GH200 144G HBM3e", "NVIDIA GH200 144G HBM3e"),
            ("NVIDIA RTX 6000D", "NVIDIA RTX 6000D"),
            (
                "NVIDIA RTX PRO 6000 Blackwell Workstation Edition",
                "NVIDIA RTX PRO 6000 Blackwell Workstation Edition",
            ),
            ("NVIDIA A100-host01", ""),
        ] {
            assert_eq!(public_model(input), want, "for {input}");
        }
        assert_eq!(public_model("NVIDIA host01"), "");
        assert_eq!(public_model("NVIDIA GeForce RTX 4070-host01"), "");
        let gpu: GPU =
            serde_json::from_str(r#"{"name":"host01 NVIDIA RTX A6000 S/N ABC123"}"#).unwrap();
        assert_eq!(gpu.name, "NVIDIA RTX A6000");
    }

    #[test]
    fn normalize_and_validate_challenge_canonicalize_boundaries() {
        let mut p = sample();
        p.gpu.pci_id = " 10DE:2216 ".into();
        p.gpu.subsys_id = " 196E:138B ".into();
        p.gpu.arch = " GA102 ".into();
        p.gpu.vbios = " 94.02.71.40.8A ".into();
        p.unlock.feat_plm = " 0xFFFFFFFF ".into();
        normalize_payload(&mut p);
        assert_eq!(p.gpu.pci_id, "10de:2216");
        assert_eq!(p.gpu.subsys_id, "196e:138b");
        assert_eq!(p.gpu.arch, "ga102");
        assert_eq!(p.gpu.vbios, "94.02.71.40.8a");
        assert_eq!(p.unlock.feat_plm, "0xffffffff");

        let ok = Challenge {
            challenge: "v1.2100000000.18.000102030405060708090a0b0c0d0e0f.deadbeef.abcd".into(),
            seed_hex: "000102030405060708090a0b0c0d0e0f".into(),
            difficulty: 18,
            expires_at: 200,
        };
        assert!(validate_challenge(&ok, 100).is_ok());
        assert!(validate_challenge(&ok, 200).is_err());
        let mut bad = ok.clone();
        bad.challenge = "bad token!".into();
        assert!(validate_challenge(&bad, 100).is_err());
        let mut long = ok;
        long.challenge = "a".repeat(257);
        assert!(validate_challenge(&long, 100).is_err());
    }

    #[test]
    fn validate_public_metadata_and_oc() {
        let mut p = sample();
        validate_payload(&p).unwrap();
        p.client.nick = "bad nick".into();
        assert!(validate_payload(&p).is_err());
        p.client.nick.clear();
        p.gpu.driver = "/driver/path".into();
        assert!(validate_payload(&p).is_err());
        p.gpu.driver.clear();
        p.unlock.evidence = Some("unspecified".into());
        assert!(validate_payload(&p).is_err());
        p.unlock.evidence = Some("compute_verified".into());
        p.oc = Some(OC {
            core_offset_mhz: Some(-50),
            vf_curve_mhz_mv: vec![[1200, 850]; 12],
            ..Default::default()
        });
        validate_payload(&p).unwrap();
        let value = serde_json::to_value(&p).unwrap();
        assert!(value["oc"]["power_limit_w"].is_null());
        assert_eq!(value["oc"]["core_offset_mhz"], -50);
        p.oc.as_mut().unwrap().vf_curve_mhz_mv.push([1500, 880]);
        assert!(validate_payload(&p).is_err());
    }

    #[test]
    fn flat_submission_obeys_inclusive_wire_limit() {
        let mut s = Submission {
            payload: sample(),
            canary_digest: "b6d934683c8e2248".into(),
            ..Default::default()
        };
        let bytes = encode_submission_bytes(&s).unwrap();
        let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(json["schema"], SCHEMA);
        assert_eq!(json["pow_nonce"], 0);
        assert!(json.get("payload").is_none());
        assert!(json.get("oc").is_none());
        assert!(json["bench"].get("sdc_errors").is_none());
        let decoded: Submission = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(
            fingerprint_hex(&decoded.payload),
            fingerprint_hex(&s.payload)
        );
        s.challenge = "x".repeat(2048 - bytes.len());
        assert_eq!(encode_submission_bytes(&s).unwrap().len(), 2048);
        s.challenge.push('x');
        assert!(
            encode_submission_bytes(&s)
                .unwrap_err()
                .to_string()
                .contains("2048")
        );
    }

    #[test]
    fn sdc_failure_can_be_saved_but_never_submitted() {
        let mut s = Submission {
            payload: sample(),
            ..Default::default()
        };
        s.payload.bench.as_mut().unwrap().sdc_errors = 1;
        let local = serde_json::to_value(&s.payload).unwrap();
        assert_eq!(local["bench"]["sdc_errors"], 1);
        assert!(encode_submission_bytes(&s).is_err());
    }
}
