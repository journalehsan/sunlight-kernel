pub const JPEG: &[u8] = include_bytes!("../fixtures/jpeg/SOLID.JPG");
pub fn chunk(tag: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut bytes = [tag.as_slice(), &(data.len() as u32).to_le_bytes(), data].concat();
    if data.len() % 2 != 0 {
        bytes.push(91)
    }
    bytes
}
pub fn list(tag: &[u8; 4], data: &[u8]) -> Vec<u8> {
    chunk(b"LIST", &[tag.as_slice(), data].concat())
}
pub fn file(data: &[u8]) -> Vec<u8> {
    let mut main = [0; 56];
    main[16] = 255;
    main[24] = 1;
    main[32] = 16;
    main[36] = 16;
    let mut stream = [0; 56];
    stream[..8].copy_from_slice(b"vidsMJPG");
    stream[20] = 1;
    stream[24] = 24;
    stream[28] = 9;
    let mut format = [0; 40];
    format[0] = 40;
    format[4] = 16;
    format[8] = 16;
    format[12] = 1;
    format[14] = 24;
    format[16..20].copy_from_slice(b"MJPG");
    let desc = list(
        b"strl",
        &[chunk(b"strh", &stream), chunk(b"strf", &format)].concat(),
    );
    let headers = list(b"hdrl", &[chunk(b"avih", &main), desc].concat());
    chunk(
        b"RIFF",
        &[b"AVI ".to_vec(), headers, list(b"movi", data)].concat(),
    )
}
