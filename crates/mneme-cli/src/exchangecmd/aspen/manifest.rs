//! Canonical artifact names and the signed manifest a pushed bundle carries.
//!
//! Bundles and chunks live in disjoint namespaces fixed by their names alone:
//! a bundle is `<digest>.json` at the top of a device's tree, where the hex is
//! Mneme's source digest (BLAKE3) of the bundle bytes; a chunk is `assets/<asset>/<index>.chunk`.
//! Any other spelling, including filesystem-equivalent ones such as `./x` or
//! `a//b`, is refused, so one artifact has exactly one name and kind.
//!
//! A pushed bundle carries a [`SignedManifest`]: the device, the bundle's name,
//! digest and length, the complete `(scope, eligibility_generation,
//! head_digest)` set of the exported snapshot, the [`Lineage`] binding that
//! head into the workspace's history tree, and every chunk travelling with
//! it, signed with the device's exchange key under a domain separator.
//! A relay that trusts that key verifies the signature and authenticates the
//! bundle itself against exactly the declared scopes, so the declared heads
//! are bound to the bytes and cover every record, barrier and asset in them.
//!
//! [`Lineage`]: super::lineage::Lineage

pub(crate) const MANIFEST_SCHEMA: &str = "mneme.aspen-bundle-manifest.v1";
const SIGNATURE_DOMAIN: &[u8] = b"mneme.aspen-bundle-manifest.v1\0";
const CHUNK_DIRECTORY: &str = "assets";
const BUNDLE_SUFFIX: &str = ".json";
const CHUNK_SUFFIX: &str = ".chunk";
/// Largest chunk index a name may carry (an asset is at most 256 chunks today).
const MAX_CHUNK_INDEX: u32 = 1_000_000;

/// The two artifact kinds a relay stores.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Bundle,
    Chunk,
}

impl Kind {
    /// The kind an operation addresses.
    pub(crate) fn of_operation(operation: &str) -> Option<Self> {
        match operation {
            "put-bundle" | "get-bundle" => Some(Self::Bundle),
            "put-chunk" | "get-chunk" => Some(Self::Chunk),
            _ => None,
        }
    }

    pub(crate) fn get_operation(self) -> &'static str {
        match self {
            Self::Bundle => "get-bundle",
            Self::Chunk => "get-chunk",
        }
    }

    pub(crate) fn put_operation(self) -> &'static str {
        match self {
            Self::Bundle => "put-bundle",
            Self::Chunk => "put-chunk",
        }
    }
}

/// A canonically named artifact.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Name {
    /// `<digest>.json`.
    Bundle { digest: String },
    /// `assets/<asset>/<index>.chunk`.
    Chunk { asset: String, index: u32 },
}

impl Name {
    pub(crate) fn kind(&self) -> Kind {
        match self {
            Self::Bundle { .. } => Kind::Bundle,
            Self::Chunk { .. } => Kind::Chunk,
        }
    }
}

pub(crate) fn is_digest_hex(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// Parse a relative artifact name, refusing every non-canonical spelling.
pub(crate) fn parse_name(rel: &str) -> Result<Name, String> {
    let invalid = || {
        format!(
            "invalid artifact name {rel:?}: expected <digest>.json or assets/<digest>/<index>.chunk"
        )
    };
    if let Some(digest) = rel.strip_suffix(BUNDLE_SUFFIX) {
        if !is_digest_hex(digest) {
            return Err(invalid());
        }
        return Ok(Name::Bundle {
            digest: digest.to_owned(),
        });
    }
    let mut parts = rel.split('/');
    let (Some(directory), Some(asset), Some(file), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(invalid());
    };
    let index = file.strip_suffix(CHUNK_SUFFIX).ok_or_else(invalid)?;
    let canonical_index = !index.is_empty()
        && index.bytes().all(|byte| byte.is_ascii_digit())
        && (index == "0" || !index.starts_with('0'));
    if directory != CHUNK_DIRECTORY || !is_digest_hex(asset) || !canonical_index {
        return Err(invalid());
    }
    let index = index
        .parse::<u32>()
        .ok()
        .filter(|index| *index <= MAX_CHUNK_INDEX)
        .ok_or_else(invalid)?;
    Ok(Name::Chunk {
        asset: asset.to_owned(),
        index,
    })
}

/// The kind `operation` addresses, refused unless `rel` names that kind.
pub(crate) fn name_for(operation: &str, rel: &str) -> Result<Name, String> {
    let expected = Kind::of_operation(operation)
        .ok_or_else(|| format!("operation {operation} addresses no artifact"))?;
    let name = parse_name(rel)?;
    if name.kind() != expected {
        return Err(format!(
            "{operation} cannot address {rel:?}: bundle and chunk names are disjoint"
        ));
    }
    Ok(name)
}

/// The canonical name of a bundle with these bytes.
pub(crate) fn bundle_name(bytes: &[u8]) -> String {
    format!(
        "{}{BUNDLE_SUFFIX}",
        mneme_core::ContentDigest::of_source_bytes(bytes).to_hex()
    )
}

/// One chunk a manifest binds to its bundle.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ChunkEntry {
    pub(crate) rel_path: String,
    pub(crate) sha256: String,
    pub(crate) bytes: u64,
}

/// The signed body of a bundle manifest.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ManifestBody {
    pub(crate) schema: String,
    pub(crate) device: String,
    pub(crate) rel_path: String,
    pub(crate) sha256: String,
    pub(crate) bytes: u64,
    pub(crate) scope_heads: Vec<super::state::ScopeHead>,
    /// The exported head's place in the workspace history, which lets the
    /// relay verify that it descends from a recorded barrier head.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) lineage: Option<super::lineage::Lineage>,
    pub(crate) chunks: Vec<ChunkEntry>,
}

/// A manifest body and the device key's Ed25519 signature over it.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct SignedManifest {
    pub(crate) body: ManifestBody,
    /// 128 lowercase hexadecimal digits.
    pub(crate) signature: String,
}

impl ManifestBody {
    fn signing_message(&self) -> Result<Vec<u8>, String> {
        let encoded =
            serde_json::to_vec(self).map_err(|error| format!("encode manifest: {error}"))?;
        let mut message = Vec::with_capacity(SIGNATURE_DOMAIN.len().saturating_add(encoded.len()));
        message.extend_from_slice(SIGNATURE_DOMAIN);
        message.extend_from_slice(&encoded);
        Ok(message)
    }

    /// Validate the body's own shape: schema, names, digests, canonical order.
    pub(crate) fn validate(&self, max_chunks: usize) -> Result<(), String> {
        if self.schema != MANIFEST_SCHEMA {
            return Err(format!("unsupported manifest schema {:?}", self.schema));
        }
        if parse_name(&self.rel_path)?.kind() != Kind::Bundle || !is_digest_hex(&self.sha256) {
            return Err("manifest does not name a bundle and its sha256".to_owned());
        }
        if self.scope_heads.is_empty() {
            return Err("manifest declares no scope heads".to_owned());
        }
        if super::state::canonical_heads(&self.scope_heads)? != self.scope_heads {
            return Err("manifest scope heads are not in canonical order".to_owned());
        }
        if let Some(lineage) = &self.lineage {
            for head in &self.scope_heads {
                lineage
                    .binds(head.eligibility_generation, &head.head_digest)
                    .map_err(|detail| format!("manifest lineage for {}: {detail}", head.scope))?;
            }
        }
        if self.chunks.len() > max_chunks {
            return Err(format!(
                "manifest binds {} chunks, exceeding limit {max_chunks}",
                self.chunks.len()
            ));
        }
        let ordered = self.chunks.windows(2).all(|pair| {
            pair.first().map(|chunk| &chunk.rel_path) < pair.get(1).map(|chunk| &chunk.rel_path)
        });
        if !ordered {
            return Err("manifest chunks are not unique and sorted by name".to_owned());
        }
        for chunk in &self.chunks {
            if parse_name(&chunk.rel_path)?.kind() != Kind::Chunk || !is_digest_hex(&chunk.sha256) {
                return Err(format!("manifest chunk {:?} is malformed", chunk.rel_path));
            }
        }
        Ok(())
    }

    /// Sign with the device's 32-byte exchange secret.
    pub(crate) fn sign(self, secret: &[u8; 32]) -> Result<SignedManifest, String> {
        let message = self.signing_message()?;
        let signature = iroh::SecretKey::from_bytes(secret)
            .sign(&message)
            .to_bytes();
        Ok(SignedManifest {
            body: self,
            signature: hex(&signature),
        })
    }
}

impl SignedManifest {
    /// Verify the signature against a trusted device key.
    pub(crate) fn verify(&self, key: &iroh::PublicKey) -> Result<(), String> {
        let bytes = decode_hex::<64>(&self.signature)
            .ok_or_else(|| "manifest signature must be 128 hexadecimal digits".to_owned())?;
        let signature = iroh::Signature::from_bytes(&bytes);
        key.verify(&self.body.signing_message()?, &signature)
            .map_err(|_| {
                "manifest signature does not verify against the trusted device key".to_owned()
            })
    }
}

/// Parse a 32-byte Ed25519 public key from 64 hexadecimal digits.
pub(crate) fn parse_public_key(text: &str) -> Result<iroh::PublicKey, String> {
    let bytes = decode_hex::<32>(text)
        .ok_or_else(|| "public key must be 64 hexadecimal digits".to_owned())?;
    iroh::PublicKey::from_bytes(&bytes)
        .map_err(|_| "public key is not a valid Ed25519 key".to_owned())
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut text = String::with_capacity(bytes.len().saturating_mul(2));
    for byte in bytes {
        text.push(char::from(DIGITS[usize::from(byte >> 4)]));
        text.push(char::from(DIGITS[usize::from(byte & 0x0f)]));
    }
    text
}

pub(crate) fn decode_hex<const N: usize>(text: &str) -> Option<[u8; N]> {
    if text.len() != N.checked_mul(2)? {
        return None;
    }
    let mut bytes = [0_u8; N];
    let (pairs, _) = text.as_bytes().as_chunks::<2>();
    for (slot, [high, low]) in bytes.iter_mut().zip(pairs) {
        let high = nibble(*high)?;
        let low = nibble(*low)?;
        *slot = (high << 4) | low;
    }
    Some(bytes)
}

fn nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn digest(fill: char) -> String {
        std::iter::repeat_n(fill, 64).collect()
    }

    #[test]
    fn names_are_canonical_and_kinds_disjoint() {
        let bundle = format!("{}.json", digest('a'));
        let chunk = format!("assets/{}/3.chunk", digest('b'));
        assert_eq!(
            parse_name(&bundle).map(|name| name.kind()),
            Ok(Kind::Bundle)
        );
        assert_eq!(parse_name(&chunk).map(|name| name.kind()), Ok(Kind::Chunk));
        for bad in [
            format!("./{bundle}"),
            format!("assets//{}/3.chunk", digest('b')),
            format!("assets/{}/03.chunk", digest('b')),
            format!("assets/{}/3.chunk/", digest('b')),
            format!("assets/{}.json", digest('b')),
            format!("{}.json", digest('A')),
            format!("x/{bundle}"),
            "bundle.json".to_owned(),
            ".aspen-relay/state.json".to_owned(),
        ] {
            assert!(parse_name(&bad).is_err(), "{bad}");
        }
        assert!(name_for("put-chunk", &bundle).is_err());
        assert!(name_for("get-bundle", &chunk).is_err());
        assert!(name_for("put-bundle", &bundle).is_ok());
    }

    #[test]
    fn a_signed_manifest_verifies_only_unaltered() -> Result<(), String> {
        let secret = [7_u8; 32];
        let key = parse_public_key(&hex(iroh::SecretKey::from_bytes(&secret)
            .public()
            .as_bytes()))?;
        let body = ManifestBody {
            schema: MANIFEST_SCHEMA.to_owned(),
            device: "node-a".to_owned(),
            rel_path: format!("{}.json", digest('a')),
            sha256: digest('c'),
            bytes: 2,
            scope_heads: vec![super::super::state::ScopeHead {
                scope: "user:shared".to_owned(),
                eligibility_generation: 1,
                head_digest: digest('d'),
            }],
            lineage: None,
            chunks: Vec::new(),
        };
        body.validate(8)?;
        let signed = body.sign(&secret)?;
        signed.verify(&key)?;
        let mut raised = signed.clone();
        if let Some(head) = raised.body.scope_heads.first_mut() {
            head.eligibility_generation = 9;
        }
        assert!(raised.verify(&key).is_err());
        let stranger = parse_public_key(&hex(iroh::SecretKey::from_bytes(&[8_u8; 32])
            .public()
            .as_bytes()))?;
        assert!(signed.verify(&stranger).is_err());
        Ok(())
    }
}
