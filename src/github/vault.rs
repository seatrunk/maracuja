use super::*;
use rand::{RngCore, rngs::OsRng};
use ring::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use std::{
    fs::{OpenOptions, read},
    io::Write,
    path::Path,
};

pub struct Vault(LessSafeKey);
impl Vault {
    pub fn load(dir: &Path) -> std::io::Result<Self> {
        let file = dir.join("integrations.key");
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let key = match opts.open(&file) {
            Ok(mut f) => {
                let mut bytes = vec![0u8; 32];
                OsRng.fill_bytes(&mut bytes);
                f.write_all(&bytes)?;
                f.sync_all()?;
                bytes
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => read(file)?,
            Err(e) => return Err(e),
        };
        let key = UnboundKey::new(&AES_256_GCM, &key)
            .map_err(|_| std::io::Error::other("Chave das integrações inválida."))?;
        Ok(Self(LessSafeKey::new(key)))
    }
    pub fn seal(&self, context: &str, token: &str) -> Result<Vec<u8>> {
        let mut n = [0u8; 12];
        OsRng.fill_bytes(&mut n);
        let mut bytes = token.as_bytes().to_vec();
        self.0
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(n),
                Aad::from(context.as_bytes()),
                &mut bytes,
            )
            .map_err(|_| Error(500, "Erro ao proteger a credencial."))?;
        Ok([n.as_slice(), &bytes].concat())
    }
    pub fn open(&self, context: &str, mut data: Vec<u8>) -> Result<String> {
        let fail = || Error(409, "Reconecte a integração ou restaure a chave do backup.");
        let (nonce, bytes) = data.split_at_mut_checked(12).ok_or_else(fail)?;
        let plain = self
            .0
            .open_in_place(
                Nonce::try_assume_unique_for_key(nonce).map_err(|_| fail())?,
                Aad::from(context.as_bytes()),
                bytes,
            )
            .map_err(|_| fail())?;
        String::from_utf8(plain.to_vec()).map_err(|_| fail())
    }
}
