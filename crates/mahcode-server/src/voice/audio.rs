//! Ogg/Opus (what Telegram voice messages are) to 16 kHz mono samples. The
//! file is untrusted: every size is bounded and nothing is written to disk.

use ogg::PacketReader;
use opus_decoder::OpusDecoder;

use super::VoiceError;

pub(super) const SAMPLE_RATE: usize = 16_000;
/// A frame quieter than this (mean square, about -55 dB) is silence.
const QUIET: f32 = 3.0e-6;
const FRAME: usize = SAMPLE_RATE / 50;

pub(super) fn decode(bytes: &[u8], max_seconds: u32) -> Result<Vec<f32>, VoiceError> {
    let limit = SAMPLE_RATE * max_seconds as usize;
    let mut reader = PacketReader::new(std::io::Cursor::new(bytes));
    let mut next = || reader.read_packet().map_err(|_| VoiceError::Unreadable);

    let head = next()?.ok_or(VoiceError::Unreadable)?;
    let serial = head.stream_serial();
    // Mapping family 0: mono or stereo, one stream.
    let data = &head.data;
    if data.len() < 19 || &data[..8] != b"OpusHead" || !matches!(data[9], 1 | 2) || data[18] != 0 {
        return Err(VoiceError::Unreadable);
    }
    // Given in 48 kHz samples.
    let mut skip = usize::from(u16::from_le_bytes([data[10], data[11]])) / 3;
    let tags = next()?.ok_or(VoiceError::Unreadable)?;
    if !tags.data.starts_with(b"OpusTags") {
        return Err(VoiceError::Unreadable);
    }
    // Opus itself resamples and downmixes.
    let mut decoder =
        OpusDecoder::new(SAMPLE_RATE as u32, 1).map_err(|_| VoiceError::Unreadable)?;
    let mut frame = vec![0.0_f32; decoder.max_frame_size_per_channel()];
    let mut samples = Vec::new();
    while let Some(packet) = next()? {
        if packet.stream_serial() != serial || packet.data.is_empty() {
            continue;
        }
        let count = decoder
            .decode_float(&packet.data, &mut frame, false)
            .map_err(|_| VoiceError::Unreadable)?;
        let count = count.min(frame.len());
        let skipped = skip.min(count);
        skip -= skipped;
        if samples.len() + (count - skipped) > limit {
            return Err(VoiceError::TooLong);
        }
        samples.extend_from_slice(&frame[skipped..count]);
    }
    if is_silent(&samples) {
        return Err(VoiceError::Silent);
    }
    Ok(samples)
}

fn energy(frame: &[f32]) -> f32 {
    frame.iter().map(|s| s * s).sum::<f32>() / frame.len().max(1) as f32
}

fn is_silent(samples: &[f32]) -> bool {
    samples.chunks(FRAME).all(|frame| energy(frame) < QUIET)
}

/// Pieces of at most `longest` samples, each cut at the quietest moment of the
/// last quarter, so a long recording is not split inside a word.
#[cfg_attr(not(feature = "voice"), allow(dead_code))]
pub(super) fn pieces(mut samples: &[f32], longest: usize) -> Vec<&[f32]> {
    let mut out = Vec::new();
    while samples.len() > longest {
        let from = longest - longest / 4;
        let quietest = samples[from..longest]
            .chunks_exact(FRAME)
            .enumerate()
            .min_by(|a, b| energy(a.1).total_cmp(&energy(b.1)));
        let cut = quietest.map_or(longest, |(at, _)| from + at * FRAME + FRAME / 2);
        let (piece, rest) = samples.split_at(cut);
        out.push(piece);
        samples = rest;
    }
    out.push(samples);
    out
}

/// A 16-bit mono WAV file, which every transcription server reads.
pub(super) fn wav(samples: &[f32]) -> Vec<u8> {
    let data = (samples.len() * 2) as u32;
    let rate = SAMPLE_RATE as u32;
    let mut out = Vec::with_capacity(44 + data as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16_u32.to_le_bytes());
    // PCM, one channel.
    out.extend_from_slice(&1_u16.to_le_bytes());
    out.extend_from_slice(&1_u16.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * 2).to_le_bytes());
    out.extend_from_slice(&2_u16.to_le_bytes());
    out.extend_from_slice(&16_u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data.to_le_bytes());
    for sample in samples {
        let value = (sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16;
        out.extend_from_slice(&value.to_le_bytes());
    }
    out
}

#[cfg(test)]
#[path = "audio_tests.rs"]
mod tests;
