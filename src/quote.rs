use std::fmt::Write;

const fn decode<const N: usize>(digits: &[u8]) -> [u16; N] {
    let (mut bounds, mut filled, mut at) = ([0; N], 0, 0);
    let (mut bound, mut shift) = (0, 0);
    while at < digits.len() {
        let digit = digits[at].wrapping_sub(b'0') as u32;
        at += 1;
        if digit < 64 {
            bound += (digit & 31) << shift;
            shift += 5;
            if digit < 32 {
                bounds[filled] = bound as u16;
                filled += 1;
                shift = 0;
            }
        }
    }
    bounds
}

static PLANE_0: [u16; 676] = decode(
    br#"
P1o2R1<1ZF2647111D1]<1V12b1231g18K46AF1P61`12k12U3>k12a12?1L211;5P17[21Q518222F17113429222481421
52I2316422F17121212211542233174117A:319131F1712152:131321?42<771318222F1712152922237342152B:2163
31432111232333<4533142161>E5=131G1@291314721312242:7F131G1:152913147253142:13<=131c113164@2J131B
3H191127314611186:23<j14MU1211151H111G2511171:24P1X21T14W11T11?1=U1V611512i;142711142Y1142Q11427
11142?1i1142S22P13J6f2262PD1L3i27F9H9D<=1312<n22:6:6>1;6i27[15V2:O1<4<413Z125;\14J6;3n12Q21M2;6:
6>2^12<D]21V58l13?3n15[12;8[15f@262V126281111111O2e11?1>261C2319AH8_1A22K1=3R1>Q1?\44jDF;Edh12n;
5]111512h172>H97171717171717171n3R1J1i2<f6J@1o11f22W35[11n21f29`11]cL3g19l:Dh58m6Dl13:6h18V28<6d
3;N3^21;4Q11g19>2:2W3HL:6262697171l14n32:6Tm:<G4a1TX8^;2Z3V17<55J151112121ZDP1Z16c11C14451W44n53
62626233717=2
"#,
);

static PLANE_1: [u16; 788] = decode(
    br#"
0<1J1C121?2>R1k3534]13h21=31_1^1R4M3a1?L4T19N5[15N1U14>Z1n42:6T14T14X18d1;<1?17121;1?17123d1<g99
F:8H61Z119U26211\112312G1X289`1C125Q13K5KV1h14D2b11258131M234:797P2P1W14<9f13M2K5J74<7`2Y2g1c1=c
17^18:6V13M82`6O1Z11322@689Q1^18Z1FJV1LDG9^24T19n115=I7:6e11B8W19P31D;B1_1n1711141?1;6k15:641822
2F1712151:22232161572735;:11211V11:1121141:1282Ml215NX28:V5f12V1R1U2;:6=Cj16:6DLK2?4Gi5l1T3c2<82
128121N122<9:V282^12;KX28c2=Y27:f28h2R1>:691]11>:M3P12F1>Y27121\13112198:66121U112167:6\14:f7I7A
1Y13Me21?b1=kLV3_315;T6\b2S3=`Q1@F:kl35WBie6j1Vf1iA7O1:4a21:6N26:V2::171E5C`=j1V6k25I2I\1[24i17A
P25;79fV7Y1P1Q3c3m_8417121S9?1M321>48\<TX2[35=397:24Pk3m73d=6G?A?^12G9d3l1f7:W12Z28`3EV2j3D<D<g2
9IW4e21W2122122241<11171Q21428171L141511371d:2T92nE?51?`R1O66e671A2712155n1Q11`3]13>2:42P:OAj151
`>Z1f6[141P6O1F82P7714121?1U62@Y1\24:42aHT2\2m1R641K1211211:141111614111111312112111111111121124
171414111:1A53151Ad12^8\14T3<?2?1?1U1:^5h1M=\14972>6j4iN3A3=3j66<41?<4h18:6X18N2<42>9W1h:8>2=3;3
i1114@2<4:7c41W3
"#,
);

fn printable(rune: char) -> bool {
    let code = u32::from(rune) as u16;
    match rune {
        ..'\u{10000}' => PLANE_0.partition_point(|&bound| bound <= code) % 2 == 1,
        ..'\u{20000}' => PLANE_1.partition_point(|&bound| bound <= code) % 2 == 1,
        '\u{20000}'..='\u{2a6df}'
        | '\u{2a700}'..='\u{2b81d}'
        | '\u{2b820}'..='\u{2cead}'
        | '\u{2ceb0}'..='\u{2ebe0}'
        | '\u{2ebf0}'..='\u{2ee5d}'
        | '\u{2f800}'..='\u{2fa1d}'
        | '\u{30000}'..='\u{3134a}'
        | '\u{31350}'..='\u{33479}'
        | '\u{e0100}'..='\u{e01ef}' => true,
        _ => false,
    }
}

pub fn quote(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    write_quoted(&mut out, text, false);
    out
}

pub fn write_quoted(out: &mut String, text: &str, ascii: bool) {
    out.push('"');
    let mut start = 0;
    for (at, byte) in text.bytes().enumerate() {
        match byte {
            b'"' | b'\\' => {
                out.push_str(&text[start..at]);
                out.push('\\');
                start = at;
                continue;
            }
            b' '..=b'~' | 0x80..0xc0 => continue,
            _ => {}
        }
        let rune = text[at..].chars().next().unwrap_or_default();
        if !ascii && !rune.is_ascii() && printable(rune) {
            continue;
        }
        out.push_str(&text[start..at]);
        start = at + rune.len_utf8();
        out.push('\\');
        let _ = match rune {
            '\u{7}'..='\r' => out.write_char(char::from(b"abtnvfr"[rune as usize - 7])),
            '\0'..='\u{7f}' => write!(out, "x{:02x}", u32::from(rune)),
            '\u{80}'..='\u{ffff}' => write!(out, "u{:04x}", u32::from(rune)),
            _ => write!(out, "U{:08x}", u32::from(rune)),
        };
    }
    out.push_str(&text[start..]);
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::printable;

    #[test]
    fn printable_characters_are_the_letters_marks_numbers_punctuation_and_symbols_of_unicode_17() {
        for rune in '\u{80}'..=char::MAX {
            let ignorable = matches!(rune, '\u{34f}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}'
                | '\u{180b}'..='\u{180d}' | '\u{180f}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}'
                | '\u{ffa0}' | '\u{e0100}'..='\u{e01ef}');
            let shown = format!("a{rune}").escape_debug().count() == 2;
            assert_eq!(printable(rune), shown || ignorable, "{rune:?}");
        }
    }
}
