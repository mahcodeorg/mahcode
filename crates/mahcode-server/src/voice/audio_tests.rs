use super::*;
use crate::voice::{SAMPLE, VoiceError};

const SILENT: &[u8] = include_bytes!("silent.ogg");

#[test]
fn a_telegram_style_recording_becomes_16khz_mono() {
    let samples = decode(SAMPLE, 600).unwrap();
    let seconds = samples.len() as f32 / SAMPLE_RATE as f32;
    assert!((7.3..7.6).contains(&seconds), "{seconds}");
    assert!(samples.iter().all(|s| s.abs() <= 1.0));
}

#[test]
fn silence_length_and_rubbish_are_told_apart() {
    assert_eq!(decode(SILENT, 600), Err(VoiceError::Silent));
    assert_eq!(decode(SAMPLE, 3), Err(VoiceError::TooLong));
    assert_eq!(decode(b"", 600), Err(VoiceError::Unreadable));
    assert_eq!(decode(b"ID3 not an ogg file", 600), Err(VoiceError::Unreadable));
}

#[test]
fn damaged_files_are_errors_not_panics() {
    for cut in [1, 30, 60, 200, 5000, SAMPLE.len() - 3] {
        let _ = decode(&SAMPLE[..cut], 600);
    }
    for at in (0..SAMPLE.len()).step_by(97) {
        let mut damaged = SAMPLE.to_vec();
        damaged[at] ^= 0xff;
        let _ = decode(&damaged, 600);
    }
}

#[test]
fn a_long_recording_is_cut_where_it_is_quiet() {
    let mut samples = vec![0.5_f32; SAMPLE_RATE * 25];
    // A pause at 8.5 s.
    let pause = SAMPLE_RATE * 17 / 2;
    samples[pause..pause + SAMPLE_RATE / 5].fill(0.0);
    let parts = pieces(&samples, SAMPLE_RATE * 10);
    assert!(parts.iter().all(|p| p.len() <= SAMPLE_RATE * 10));
    assert_eq!(parts.iter().map(|p| p.len()).sum::<usize>(), samples.len());
    assert!((pause..pause + SAMPLE_RATE / 5).contains(&parts[0].len()));
    assert_eq!(pieces(&samples[..100], 1000).len(), 1);
}

#[test]
fn wav_has_a_header_and_the_samples() {
    let file = wav(&[0.0, 1.0, -1.0]);
    assert_eq!(&file[..4], b"RIFF");
    assert_eq!(&file[8..15], b"WAVEfmt");
    assert_eq!(file.len(), 44 + 6);
    assert_eq!(&file[46..48], &i16::MAX.to_le_bytes());
}
