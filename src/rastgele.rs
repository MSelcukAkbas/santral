use windows_sys::Win32::Security::Cryptography::{
    BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom,
};

fn baytlar<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    let durum = unsafe {
        BCryptGenRandom(
            std::ptr::null_mut(),
            b.as_mut_ptr(),
            N as u32,
            BCRYPT_USE_SYSTEM_PREFERRED_RNG,
        )
    };
    assert_eq!(durum, 0, "the system random generator failed");
    b
}

pub fn onaltilik(uzunluk: usize) -> String {
    let mut s: String = baytlar::<32>().iter().map(|b| format!("{b:02x}")).collect();
    s.truncate(uzunluk);
    s
}

pub fn uuid() -> String {
    let mut b = baytlar::<16>();
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &h[..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..]
    )
}

#[cfg(test)]
mod testler {
    #[test]
    fn uuid_dorduncu_surum_ve_benzersiz() {
        let (a, b) = (super::uuid(), super::uuid());
        assert_ne!(a, b);
        assert_eq!(a.len(), 36);
        assert_eq!(&a[14..15], "4");
        assert!("89ab".contains(&a[19..20]));
        assert_eq!(super::onaltilik(64).len(), 64);
    }
}
