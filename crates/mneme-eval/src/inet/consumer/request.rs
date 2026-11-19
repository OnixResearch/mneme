//! The durable request binding record and its consumer binding identity.

/// The committed workspace revision the features were read from.
#[derive(Clone, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SnapshotBinding {
    /// Genesis revision of the workspace: its stable identity.
    pub workspace: String,
    /// The committed revision the features were extracted from.
    pub revision: String,
}

/// The feature extraction and the result document schema the request used.
#[derive(Clone, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SchemaBinding {
    /// Snapshot feature extraction schema.
    pub features: String,
    /// Producer result document schema.
    pub result: String,
}

impl SchemaBinding {
    /// The schemas this build of Mneme applies.
    pub fn current() -> Self {
        SchemaBinding {
            features: super::contract::FEATURE_SCHEMA.to_owned(),
            result: super::contract::RESULT_SCHEMA.to_owned(),
        }
    }
}

/// The principal and the exact scope set the features were filtered by.
#[derive(Clone, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AuthorizationBinding {
    /// Authenticated local principal.
    pub principal: String,
    /// Authorized scopes, sorted and unique, as `class:local`.
    pub scopes: Vec<String>,
}

/// The eligibility generation, which every erasure barrier advances.
#[derive(Clone, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ErasureBinding {
    /// Workspace eligibility/erasure generation.
    pub eligibility_generation: u64,
}

/// Every Mneme-owned binding a derived result depends on.
#[derive(Clone, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Bindings {
    /// Snapshot binding.
    pub snapshot: SnapshotBinding,
    /// Schema binding.
    pub schema: SchemaBinding,
    /// Authorization binding.
    pub authorization: AuthorizationBinding,
    /// Erasure binding.
    pub erasure: ErasureBinding,
}

/// The exact computation the request asks Lattice to perform.
#[derive(Clone, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Computation {
    /// BLAKE3 of the program artifact bytes.
    pub program_identity: String,
    /// Program artifact length.
    pub program_bytes: u64,
    /// BLAKE3 of the input artifact bytes.
    pub inputs_identity: String,
    /// Input artifact length.
    pub inputs_bytes: u64,
    /// First feature.
    pub x: i64,
    /// Second feature.
    pub y: i64,
    /// Required producer source revision.
    pub producer_revision: String,
    /// Required net contract.
    pub net_contract: String,
    /// Required rule table.
    pub rule_table: String,
}

/// The durable record of one bound request.
#[derive(Clone, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BindingRecord {
    /// Always [`super::contract::BINDING_FORMAT`].
    pub format: String,
    /// Always [`super::contract::BINDING_VERSION`].
    pub version: u32,
    /// Mneme-owned bindings at request time.
    pub bindings: Bindings,
    /// The requested computation.
    pub computation: Computation,
    /// [`binding_identity`] of `bindings` and `computation`; sent to Lattice
    /// as `consumer_binding`.
    pub consumer_binding: String,
}

/// One Lattice invocation of a bound request: its attempt and the artifact
/// file names inside the admitted artifact root.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Invocation<'a> {
    /// Lattice attempt identifier.
    pub attempt: &'a str,
    /// Program artifact file name.
    pub program_file: &'a str,
    /// Input artifact file name.
    pub inputs_file: &'a str,
}

/// The frozen score's two features.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Features {
    /// First feature.
    pub x: i64,
    /// Second feature.
    pub y: i64,
}

impl BindingRecord {
    /// Bind `computation` to `bindings` and derive the consumer binding.
    pub fn new(bindings: Bindings, computation: Computation) -> Result<Self, String> {
        let consumer_binding = binding_identity(&bindings, &computation)?;
        Ok(BindingRecord {
            format: super::contract::BINDING_FORMAT.to_owned(),
            version: super::contract::BINDING_VERSION,
            bindings,
            computation,
            consumer_binding,
        })
    }

    /// Decode a strictly versioned record.
    pub fn from_json(bytes: &[u8]) -> Result<Self, String> {
        let record: BindingRecord = serde_json::from_slice(bytes)
            .map_err(|error| format!("invalid consumer binding record: {error}"))?;
        let is_supported = record.format == super::contract::BINDING_FORMAT
            && record.version == super::contract::BINDING_VERSION;
        if is_supported {
            Ok(record)
        } else {
            Err("unsupported consumer binding record format or version".to_owned())
        }
    }

    /// The Lattice `arguments.json` object for one invocation of this request.
    pub fn lattice_arguments(&self, invocation: &Invocation<'_>) -> serde_json::Value {
        let mut arguments = serde_json::json!({
            "attempt": invocation.attempt,
            "program": invocation.program_file,
            "program_identity": self.computation.program_identity,
            "program_bytes": self.computation.program_bytes,
            "inputs": invocation.inputs_file,
            "inputs_identity": self.computation.inputs_identity,
            "inputs_bytes": self.computation.inputs_bytes,
            "consumer_binding": self.consumer_binding,
        });
        for (name, ceiling) in super::contract::LATTICE_CEILINGS {
            arguments[name] = serde_json::json!(ceiling);
        }
        arguments
    }
}

/// The consumer binding: BLAKE3 in key-derivation mode with
/// [`super::contract::BINDING_IDENTITY_CONTEXT`] over the compact JSON of
/// `{"bindings": …, "computation": …}` in declared field order, as 64
/// lowercase hexadecimal digits.
pub fn binding_identity(bindings: &Bindings, computation: &Computation) -> Result<String, String> {
    #[derive(serde::Serialize)]
    struct Material<'a> {
        bindings: &'a Bindings,
        computation: &'a Computation,
    }
    let material = serde_json::to_vec(&Material {
        bindings,
        computation,
    })
    .map_err(|error| format!("cannot encode the consumer binding: {error}"))?;
    Ok(
        blake3::Hasher::new_derive_key(super::contract::BINDING_IDENTITY_CONTEXT)
            .update(&material)
            .finalize()
            .to_hex()
            .to_string(),
    )
}

/// The Noble vector artifact for one row of features.
pub fn render_inputs(features: Features) -> String {
    format!(
        "noble-ngraph-vectors/0\ntypes i64 i64\nv {} {}\n",
        features.x, features.y
    )
}
