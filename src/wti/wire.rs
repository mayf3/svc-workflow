//! WTI/1 control records. Business payloads are opaque bytes and never pass
//! through the control-number encoder.
use super::*;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD as URL, Engine};
use ring::{
    aead,
    rand::{SecureRandom, SystemRandom},
    signature::{Ed25519KeyPair, KeyPair, UnparsedPublicKey, ED25519},
};
use sha2::{Digest, Sha256};

pub fn now() -> i64 {
    chrono::Utc::now().timestamp_millis()
}
pub fn id() -> String {
    Uuid::new_v4().to_string()
}
pub fn b64(b: &[u8]) -> String {
    URL.encode(b)
}
pub fn un64(s: &str) -> Result<Vec<u8>> {
    let b = URL.decode(s)?;
    ensure!(b64(&b) == s);
    Ok(b)
}
pub fn bytes(b: &[u8]) -> String {
    hex::encode(Sha256::digest(b))
}
pub fn hash(v: &Value) -> Result<String> {
    Ok(bytes(&encode(v)?))
}
pub fn uuid(s: &str) -> Result<Uuid> {
    let x = Uuid::parse_str(s)?;
    ensure!(x.to_string() == s && !x.is_nil());
    Ok(x)
}
pub fn text(v: &Value) -> Result<&str> {
    v.as_str().filter(|s| !s.is_empty()).context("string")
}
pub fn number(v: &Value) -> Result<i64> {
    let s = text(v)?;
    let n = s.parse::<i64>()?;
    ensure!(n >= 0 && n.to_string() == s);
    Ok(n)
}
pub fn digest(v: &Value) -> Result<&str> {
    let s = text(v)?;
    ensure!(
        s.len() == 64
            && s.bytes()
                .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
    );
    Ok(s)
}
pub fn fields(v: &Value, names: &str) -> Result<()> {
    let keys = v.as_object().context("object")?;
    ensure!(
        keys.len() == names.split_whitespace().count()
            && names.split_whitespace().all(|k| keys.contains_key(k)),
        "shape"
    );
    Ok(())
}
pub fn encode(v: &Value) -> Result<Vec<u8>> {
    fn append(v: &Value, out: &mut Vec<u8>) -> Result<()> {
        match v {
            Value::Object(m) => {
                out.push(b'{');
                let mut entries: Vec<_> = m.iter().collect();
                entries.sort_by(|a, b| a.0.encode_utf16().cmp(b.0.encode_utf16()));
                for (i, (k, val)) in entries.into_iter().enumerate() {
                    if i > 0 {
                        out.push(b',')
                    }
                    serde_json::to_writer(&mut *out, k)?;
                    out.push(b':');
                    append(val, out)?
                }
                out.push(b'}')
            }
            Value::Array(a) => {
                out.push(b'[');
                for (i, val) in a.iter().enumerate() {
                    if i > 0 {
                        out.push(b',')
                    }
                    append(val, out)?
                }
                out.push(b']')
            }
            Value::Number(n) => {
                ensure!(n
                    .as_i64()
                    .is_some_and(|n| n.unsigned_abs() <= 9_007_199_254_740_991));
                serde_json::to_writer(out, n)?
            }
            _ => serde_json::to_writer(out, v)?,
        }
        Ok(())
    }
    let mut out = Vec::new();
    append(v, &mut out)?;
    Ok(out)
}
pub fn canonical(b: &[u8]) -> Result<Value> {
    let v: Value = serde_json::from_slice(b)?;
    ensure!(encode(&v)? == b, "canonical");
    Ok(v)
}
fn signed(kind: &str, kid: &str, body: &Value) -> Value {
    json!({"kind":kind,"signerKeyId":kid,"body":body})
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Trust {
    pub id: String,
    pub key: String,
}
impl Trust {
    pub fn valid(&self) -> Result<()> {
        ensure!(
            !self.id.is_empty()
                && un64(&self.key)?.len() == 32
                && ![
                    "oj9esSrNf9rekYZyDOQ_PheCOSZ_hY6tUPZiRIMswQ8",
                    "qKB6UA6HZOZpqxpU_DxZxbG4PnfkqOK3Caz5oZeryuk",
                    "7ZgubKw6aYuaBBns9XGKfD87A5JBxEhAJN4QQz9oN98",
                    "tXhJ6Ekhnw6XelhRnM4m_uoJ1JKRFBUcEIyy9uNBRgw",
                    "wilREHRtG8CU_FQ6yt_Jl23QDZujtYDel2x4b641e7I"
                ]
                .contains(&self.key.as_str())
        );
        Ok(())
    }
    pub fn verify<'a>(&self, kind: &str, packet: &'a Value) -> Result<&'a Value> {
        fields(packet, "kind signerKeyId body signature")?;
        ensure!(packet["kind"] == kind && packet["signerKeyId"] == self.id);
        let body = &packet["body"];
        let input = encode(&signed(kind, &self.id, body))?;
        UnparsedPublicKey::new(&ED25519, un64(&self.key)?)
            .verify(&input, &un64(text(&packet["signature"])?)?)
            .map_err(|_| anyhow!("signature"))?;
        let start = number(&body["issuedAt"])?;
        let end = number(&body["expiresAt"])?;
        ensure!(
            body["wireProfile"] == "WTI/1"
                && start <= now()
                && now() < end
                && end - start <= 1_800_000
        );
        Ok(body)
    }
}
pub struct Signer {
    kind: &'static str,
    kid: String,
    key: Ed25519KeyPair,
}
impl Signer {
    pub fn new(kind: &'static str) -> Result<Self> {
        let pk =
            Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).map_err(|_| anyhow!("OS RNG"))?;
        let key = Ed25519KeyPair::from_pkcs8(pk.as_ref()).map_err(|_| anyhow!("key"))?;
        Ok(Self {
            kind,
            kid: id(),
            key,
        })
    }
    pub fn public(&self) -> Value {
        json!({"id":self.kid,"key":b64(self.key.public_key().as_ref())})
    }
    pub fn issue(&self, body: &Value) -> Result<Value> {
        let mut v = signed(self.kind, &self.kid, body);
        v["signature"] = json!(b64(self.key.sign(&encode(&v)?).as_ref()));
        Ok(v)
    }
}
/// Per-isolated-domain, process-lifetime object key. The temporary cluster is
/// never restarted or handed to another process for recovery.
pub struct Vault(aead::LessSafeKey);
impl Vault {
    pub fn new() -> Result<Self> {
        let mut key = [0; 32];
        SystemRandom::new()
            .fill(&mut key)
            .map_err(|_| anyhow!("OS RNG"))?;
        Ok(Self(aead::LessSafeKey::new(
            aead::UnboundKey::new(&aead::AES_256_GCM, &key).map_err(|_| anyhow!("AEAD"))?,
        )))
    }
    pub fn lock(&self, label: &str, plain: &[u8]) -> Result<Vec<u8>> {
        let mut nonce = [0; 12];
        SystemRandom::new()
            .fill(&mut nonce)
            .map_err(|_| anyhow!("OS RNG"))?;
        let mut out = plain.to_vec();
        self.0
            .seal_in_place_append_tag(
                aead::Nonce::assume_unique_for_key(nonce),
                aead::Aad::from(label.as_bytes()),
                &mut out,
            )
            .map_err(|_| anyhow!("encrypt"))?;
        out.extend(nonce);
        Ok(out)
    }
    pub fn unlock(&self, label: &str, mut data: Vec<u8>) -> Result<Vec<u8>> {
        ensure!(data.len() >= 28);
        let n = data.split_off(data.len() - 12);
        let out = self
            .0
            .open_in_place(
                aead::Nonce::try_assume_unique_for_key(&n).map_err(|_| anyhow!("nonce"))?,
                aead::Aad::from(label.as_bytes()),
                &mut data,
            )
            .map_err(|_| anyhow!("decrypt"))?;
        Ok(out.to_vec())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wire_and_object_boundaries() -> Result<()> {
        let e = json!({"eventKey":["svc","activation","1","1","0"],"kind":"TEST"});
        assert_eq!(
            hash(&e)?,
            "61b6d801e594919e333efa9a40b9de85189505d6e77207ea83edd8ca1ed05036"
        );
        assert_eq!(
            hash(&json!([[e["eventKey"], hash(&e)?]]))?,
            "f45673b5b5e039097a99f58f5f6447fcdc26dc67405708eaf4240fe035299d3f"
        );
        for bad in [
            "-0",
            "1.2",
            "9007199254740992",
            "1.0",
            "{} ",
            r#"{"a":2,"a":2}"#,
        ] {
            assert!(canonical(bad.as_bytes()).is_err());
        }
        let s = Signer::new("REQUEST")?;
        let mut p=s.issue(&json!({"wireProfile":"WTI/1","issuedAt":now().to_string(),"expiresAt":(now()+5000).to_string()}))?;
        let t: Trust = serde_json::from_value(s.public())?;
        t.verify("REQUEST", &p)?;
        p["body"]["issuedAt"] = json!("1");
        assert!(t.verify("REQUEST", &p).is_err());
        let v = Vault::new()?;
        let c = v.lock("object", b"content")?;
        assert_eq!(v.unlock("object", c.clone())?, b"content");
        assert!(v.unlock("wrong", c).is_err());
        Ok(())
    }
}
