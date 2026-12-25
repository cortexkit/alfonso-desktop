//! Just enough of the PDF standard security handler to lock a synthetic
//! document with a user password: revision 3, a 128-bit RC4 key, as ISO
//! 32000-1 section 7.6.3 gives it. A reader opens such a file by trying the
//! empty password first; here that fails, as it does for any document a
//! person has protected.

/// The 32 bytes a password is padded with (ISO 32000-1, section 7.6.3.3).
const PAD: [u8; 32] = [
    0x28, 0xBF, 0x4E, 0x5E, 0x4E, 0x75, 0x8A, 0x41, 0x64, 0x00, 0x4E, 0x56, 0xFF, 0xFA, 0x01, 0x08,
    0x2E, 0x2E, 0x00, 0xB6, 0xD0, 0x68, 0x3E, 0x80, 0x2F, 0x0C, 0xA9, 0xFE, 0x64, 0x53, 0x69, 0x7A,
];

/// Every permission granted; the user password is what keeps a reader out.
const PERMISSIONS: i32 = -4;

pub(super) struct Security {
    key: [u8; 16],
    owner: [u8; 32],
    user: [u8; 32],
    id: [u8; 16],
}

impl Security {
    /// A lock opened by `user`, or by `owner` for the owner's rights. `id`
    /// is the file identifier the trailer carries; the key depends on it.
    pub(super) fn new(user: &[u8], owner: &[u8], id: [u8; 16]) -> Self {
        let owner = owner_entry(owner, user);
        let key = file_key(user, &owner, &id);
        let mut entry = [0; 32];
        entry[..16].copy_from_slice(&user_check(&key, &id));
        // The last 16 bytes are arbitrary padding.
        entry[16..].copy_from_slice(&PAD[..16]);
        Self {
            key,
            owner,
            user: entry,
            id,
        }
    }

    /// The encryption dictionary.
    pub(super) fn dictionary(&self) -> String {
        format!(
            "<< /Filter /Standard /V 2 /R 3 /Length 128 /O <{}> /U <{}> /P {PERMISSIONS} >>",
            hex(&self.owner),
            hex(&self.user)
        )
    }

    /// The trailer's file identifier entry.
    pub(super) fn id_entry(&self) -> String {
        let id = hex(&self.id);
        format!("/ID [<{id}> <{id}>]")
    }

    /// Encrypts the data of object `number` (generation 0).
    pub(super) fn encrypt(&self, number: u32, data: &[u8]) -> Vec<u8> {
        rc4(&object_key(&self.key, number), data)
    }

    /// Whether `password` opens the file as its user, the check a reader
    /// makes before it decrypts anything (ISO 32000-1, algorithm 6).
    #[cfg(test)]
    pub(super) fn opens_with(&self, password: &[u8]) -> bool {
        let key = file_key(password, &self.owner, &self.id);
        user_check(&key, &self.id) == self.user[..16]
    }

    /// The key that encrypts object `number`'s streams.
    #[cfg(test)]
    pub(super) fn key_for(&self, number: u32) -> [u8; 16] {
        object_key(&self.key, number)
    }
}

fn padded(password: &[u8]) -> [u8; 32] {
    let mut out = PAD;
    let len = password.len().min(32);
    out[..len].copy_from_slice(&password[..len]);
    out[len..].copy_from_slice(&PAD[..32 - len]);
    out
}

/// The owner entry, `/O` (algorithm 3).
fn owner_entry(owner: &[u8], user: &[u8]) -> [u8; 32] {
    let mut key = md5(&padded(owner));
    for _ in 0..50 {
        key = md5(&key);
    }
    let value = turns(&key, padded(user).to_vec());
    value.try_into().expect("RC4 keeps the length")
}

/// The file's encryption key (algorithm 2).
fn file_key(user: &[u8], owner: &[u8; 32], id: &[u8; 16]) -> [u8; 16] {
    let mut input = padded(user).to_vec();
    input.extend_from_slice(owner);
    input.extend_from_slice(&PERMISSIONS.to_le_bytes());
    input.extend_from_slice(id);
    let mut key = md5(&input);
    for _ in 0..50 {
        key = md5(&key);
    }
    key
}

/// The first 16 bytes of the user entry, `/U` (algorithm 5).
fn user_check(key: &[u8; 16], id: &[u8; 16]) -> [u8; 16] {
    let mut input = PAD.to_vec();
    input.extend_from_slice(id);
    let value = turns(key, md5(&input).to_vec());
    value.try_into().expect("RC4 keeps the length")
}

/// RC4 with `key`, then 19 more times with the key's bytes XORed with the
/// round number, as revision 3 does for both password entries.
fn turns(key: &[u8; 16], mut value: Vec<u8>) -> Vec<u8> {
    for round in 0..=19u8 {
        let key: Vec<u8> = key.iter().map(|byte| byte ^ round).collect();
        value = rc4(&key, &value);
    }
    value
}

/// An object's key (algorithm 1): the file key, the object number's low
/// three bytes and the generation's two, hashed.
fn object_key(key: &[u8; 16], number: u32) -> [u8; 16] {
    let mut input = key.to_vec();
    input.extend_from_slice(&number.to_le_bytes()[..3]);
    input.extend_from_slice(&[0, 0]);
    md5(&input)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02X}")).collect()
}

pub(super) fn rc4(key: &[u8], data: &[u8]) -> Vec<u8> {
    let mut state: [u8; 256] = std::array::from_fn(|i| i as u8);
    let mut j = 0u8;
    for i in 0..256 {
        j = j.wrapping_add(state[i]).wrapping_add(key[i % key.len()]);
        state.swap(i, j as usize);
    }
    let (mut i, mut j) = (0u8, 0u8);
    data.iter()
        .map(|byte| {
            i = i.wrapping_add(1);
            j = j.wrapping_add(state[i as usize]);
            state.swap(i as usize, j as usize);
            byte ^ state[state[i as usize].wrapping_add(state[j as usize]) as usize]
        })
        .collect()
}

/// MD5 (RFC 1321), which the security handler is defined with. Written out
/// here so the generator needs no dependency.
pub(super) fn md5(input: &[u8]) -> [u8; 16] {
    const SHIFTS: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5,
        9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10,
        15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    const SINES: [u32; 64] = [
        0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613,
        0xfd469501, 0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be, 0x6b901122, 0xfd987193,
        0xa679438e, 0x49b40821, 0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d,
        0x02441453, 0xd8a1e681, 0xe7d3fbc8, 0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed,
        0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a, 0xfffa3942, 0x8771f681, 0x6d9d6122,
        0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70, 0x289b7ec6, 0xeaa127fa,
        0xd4ef3085, 0x04881d05, 0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665, 0xf4292244,
        0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
        0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb,
        0xeb86d391,
    ];
    let mut message = input.to_vec();
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend_from_slice(&((input.len() as u64).wrapping_mul(8)).to_le_bytes());
    let mut state: [u32; 4] = [0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476];
    for block in message.as_chunks::<64>().0 {
        let quads = block.as_chunks::<4>().0;
        let words: [u32; 16] = std::array::from_fn(|i| u32::from_le_bytes(quads[i]));
        let [mut a, mut b, mut c, mut d] = state;
        for (i, (sine, shift)) in SINES.into_iter().zip(SHIFTS).enumerate() {
            let (mix, word) = match i / 16 {
                0 => ((b & c) | (!b & d), i),
                1 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                2 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), (7 * i) % 16),
            };
            let sum = mix
                .wrapping_add(a)
                .wrapping_add(sine)
                .wrapping_add(words[word]);
            a = d;
            d = c;
            c = b;
            b = b.wrapping_add(sum.rotate_left(shift));
        }
        for (held, value) in state.iter_mut().zip([a, b, c, d]) {
            *held = held.wrapping_add(value);
        }
    }
    let mut digest = [0; 16];
    for (out, word) in digest.as_chunks_mut::<4>().0.iter_mut().zip(state) {
        *out = word.to_le_bytes();
    }
    digest
}
