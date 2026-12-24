use std::path::{Path, PathBuf};

pub struct GeciciKlasor(PathBuf);

impl GeciciKlasor {
    pub fn yeni() -> Self {
        let yol =
            std::env::temp_dir().join(format!("santral-test-{}", crate::rastgele::onaltilik(8)));
        std::fs::create_dir_all(&yol).unwrap();
        Self(yol)
    }

    pub fn yol(&self) -> &Path {
        &self.0
    }
}

impl Drop for GeciciKlasor {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
