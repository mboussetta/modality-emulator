//! Waveforms. They have no pixels to write on: the channels say that they are test data, and an
//! annotation over all of them says "SIMULATED".

use dicom_core::{DataElement, PrimitiveValue, VR};
use dicom_dictionary_std::{tags, uids};

use super::{Elements, acquired, code};
use crate::dimse::Dataset;
use crate::mpps::{SIMULATED, sequence, text};
use crate::workflow::Exam;

const SECONDS: usize = 10;
/// Seconds from one heart beat to the next: 75 beats a minute.
const BEAT: f32 = 0.8;

struct Unit {
    /// What a sample of 1 stands for.
    size: &'static str,
    code: &'static str,
    meaning: &'static str,
}

const MICROVOLT: Unit = Unit {
    size: "1",
    code: "uV",
    meaning: "microvolt",
};
const TENTH_MMHG: Unit = Unit {
    size: "0.1",
    code: "mm[Hg]",
    meaning: "mmHg",
};

struct Channel {
    label: &'static str,
    /// Code, coding scheme and meaning.
    source: (&'static str, &'static str, &'static str),
    unit: Unit,
    samples: Vec<i16>,
}

/// Samples of `signal`, which is given the time in seconds since the beat began.
fn sample(frequency: usize, signal: impl Fn(f32) -> f32) -> Vec<i16> {
    let time = |i: usize| i as f32 / frequency as f32 % BEAT;
    (0..SECONDS * frequency)
        .map(|i| signal(time(i)).round() as i16)
        .collect()
}

/// The waves P, Q, R, S and T, given by their heights in microvolts.
fn heart_beat(heights: [f32; 5]) -> impl Fn(f32) -> f32 {
    // when each wave comes and how wide it is, in seconds
    const WAVES: [(f32, f32); 5] = [
        (0.16, 0.025),
        (0.235, 0.008),
        (0.26, 0.012),
        (0.285, 0.01),
        (0.48, 0.045),
    ];
    move |time| {
        let wave = |((at, width), height): (&(f32, f32), &f32)| {
            height * (-((time - at) / width).powi(2) / 2.0).exp()
        };
        WAVES.iter().zip(&heights).map(wave).sum()
    }
}

const LEAD_I: [f32; 5] = [80.0, -50.0, 650.0, -100.0, 180.0];
const LEAD_II: [f32; 5] = [150.0, -80.0, 1000.0, -150.0, 250.0];
const LEAD_V1: [f32; 5] = [60.0, 0.0, 200.0, -900.0, -100.0];

/// Aortic pressure in mmHg: 120 over 80.
fn aorta(time: f32) -> f32 {
    match (time + BEAT - 0.3) % BEAT {
        t if t < 0.3 => 80.0 + 40.0 * (std::f32::consts::PI * t / 0.36).sin(),
        t => 100.0 - 20.0 * (t - 0.3) / 0.5,
    }
}

/// Left ventricular pressure in mmHg. It is just above the aorta's while the valve is open.
fn ventricle(time: f32) -> f32 {
    match (time + BEAT - 0.3) % BEAT {
        t if t < 0.3 => aorta(time) + 2.0,
        t if t < 0.38 => 102.0 - 98.0 * (t - 0.3) / 0.08,
        t if t < 0.75 => 4.0 + 4.0 * (t - 0.38) / 0.37,
        t => 8.0 + 74.0 * (t - 0.75) / 0.05,
    }
}

fn waveform(
    exam: &Exam,
    sop_class: &str,
    label: &str,
    frequency: usize,
    channels: Vec<Channel>,
) -> Elements {
    let short = |tag, value: u16| DataElement::new(tag, VR::US, PrimitiveValue::from(value));
    let count = channels.len();
    let samples = SECONDS * frequency;
    // one sample of each channel, then the next of each
    let data = (0..samples).flat_map(|i| channels.iter().map(move |c| c.samples[i] as u16));
    let data = PrimitiveValue::U16(data.collect());
    let definition = |channel: &Channel| {
        let (value, scheme, meaning) = channel.source;
        let unit = &channel.unit;
        Dataset::from_element_iter([
            text(tags::CHANNEL_LABEL, VR::SH, channel.label),
            text(tags::CHANNEL_STATUS, VR::CS, "TEST DATA"),
            sequence(
                tags::CHANNEL_SOURCE_SEQUENCE,
                vec![code(value, scheme, meaning)],
            ),
            text(tags::CHANNEL_SENSITIVITY, VR::DS, unit.size),
            sequence(
                tags::CHANNEL_SENSITIVITY_UNITS_SEQUENCE,
                vec![code(unit.code, "UCUM", unit.meaning)],
            ),
            text(tags::CHANNEL_SENSITIVITY_CORRECTION_FACTOR, VR::DS, "1"),
            text(tags::CHANNEL_BASELINE, VR::DS, "0"),
            text(tags::CHANNEL_SAMPLE_SKEW, VR::DS, "0"),
            short(tags::WAVEFORM_BITS_STORED, 16),
        ])
    };
    let group = Dataset::from_element_iter([
        text(tags::WAVEFORM_ORIGINALITY, VR::CS, "ORIGINAL"),
        short(tags::NUMBER_OF_WAVEFORM_CHANNELS, count as u16),
        DataElement::new(
            tags::NUMBER_OF_WAVEFORM_SAMPLES,
            VR::UL,
            PrimitiveValue::from(samples as u32),
        ),
        text(tags::SAMPLING_FREQUENCY, VR::DS, &frequency.to_string()),
        text(tags::MULTIPLEX_GROUP_LABEL, VR::SH, label),
        sequence(
            tags::CHANNEL_DEFINITION_SEQUENCE,
            channels.iter().map(definition).collect(),
        ),
        short(tags::WAVEFORM_BITS_ALLOCATED, 16),
        text(tags::WAVEFORM_SAMPLE_INTERPRETATION, VR::CS, "SS"),
        DataElement::new(tags::WAVEFORM_DATA, VR::OW, data),
    ]);
    let note = Dataset::from_element_iter([
        text(tags::UNFORMATTED_TEXT_VALUE, VR::ST, SIMULATED),
        // group 1, every channel
        DataElement::new(
            tags::REFERENCED_WAVEFORM_CHANNELS,
            VR::US,
            PrimitiveValue::U16([1, 0].into_iter().collect()),
        ),
        short(tags::ANNOTATION_GROUP_NUMBER, 0),
    ]);
    vec![
        text(tags::SOP_CLASS_UID, VR::UI, sop_class),
        acquired(exam),
        DataElement::empty(tags::ACQUISITION_CONTEXT_SEQUENCE, VR::SQ),
        sequence(tags::WAVEFORM_SEQUENCE, vec![group]),
        sequence(tags::WAVEFORM_ANNOTATION_SEQUENCE, vec![note]),
    ]
}

/// Ten seconds of a twelve-lead ECG at rest.
pub(super) fn ecg(exam: &Exam, _: usize) -> Elements {
    const FREQUENCY: usize = 500;
    // four limb leads follow from the first two
    let limb = |one: f32, two: f32| {
        let height = |i: usize| one * LEAD_I[i] + two * LEAD_II[i];
        std::array::from_fn(height)
    };
    let leads: [(&str, &str, &str, [f32; 5]); 12] = [
        ("2:1", "I", "Lead I", LEAD_I),
        ("2:2", "II", "Lead II", LEAD_II),
        ("2:61", "III", "Lead III", limb(-1.0, 1.0)),
        (
            "2:62",
            "aVR",
            "aVR, augmented voltage, right",
            limb(-0.5, -0.5),
        ),
        (
            "2:63",
            "aVL",
            "aVL, augmented voltage, left",
            limb(1.0, -0.5),
        ),
        (
            "2:64",
            "aVF",
            "aVF, augmented voltage, foot",
            limb(-0.5, 1.0),
        ),
        ("2:3", "V1", "Lead V1", LEAD_V1),
        ("2:4", "V2", "Lead V2", [80.0, 0.0, 400.0, -1200.0, 350.0]),
        ("2:5", "V3", "Lead V3", [80.0, 0.0, 700.0, -800.0, 400.0]),
        ("2:6", "V4", "Lead V4", [80.0, -60.0, 1200.0, -400.0, 400.0]),
        ("2:7", "V5", "Lead V5", [80.0, -90.0, 1100.0, -200.0, 300.0]),
        ("2:8", "V6", "Lead V6", [80.0, -90.0, 800.0, -80.0, 220.0]),
    ];
    let channel = |(value, label, meaning, heights)| Channel {
        label,
        source: (value, "MDC", meaning),
        unit: MICROVOLT,
        samples: sample(FREQUENCY, heart_beat(heights)),
    };
    let channels = leads.map(channel).into();
    let class = uids::TWELVE_LEAD_ECG_WAVEFORM_STORAGE;
    waveform(exam, class, "RHYTHM", FREQUENCY, channels)
}

/// Ten seconds of a left heart catheterisation: ECG lead II, aortic and ventricular pressure.
pub(super) fn hd(exam: &Exam, _: usize) -> Elements {
    const FREQUENCY: usize = 250;
    let pressure = |value, label, meaning, signal: fn(f32) -> f32| Channel {
        label,
        source: (value, "SCT", meaning),
        unit: TENTH_MMHG,
        samples: sample(FREQUENCY, |time| signal(time) * 10.0),
    };
    let channels = vec![
        Channel {
            label: "II",
            source: ("2:2", "MDC", "Lead II"),
            unit: MICROVOLT,
            samples: sample(FREQUENCY, heart_beat(LEAD_II)),
        },
        pressure("128444004", "AO", "Aortic pressure waveform", aorta),
        pressure(
            "128438003",
            "LV",
            "Left ventricle pressure waveform",
            ventricle,
        ),
    ];
    let class = uids::HEMODYNAMIC_WAVEFORM_STORAGE;
    let mut object = waveform(exam, class, "PRESSURES", FREQUENCY, channels);
    object.push(DataElement::empty(tags::LATERALITY, VR::CS));
    object
}

/// Ten seconds of a study of the heart's own wiring: two leads on the skin, and four catheters
/// that see the beat pass from the right atrium to the right ventricle.
pub(super) fn eps(exam: &Exam, _: usize) -> Elements {
    const FREQUENCY: usize = 1000;
    let skin = |value, label, meaning, heights| Channel {
        label,
        source: (value, "MDC", meaning),
        unit: MICROVOLT,
        samples: sample(FREQUENCY, heart_beat(heights)),
    };
    // sharp spikes: when each comes in seconds, and how high it is
    let catheter = |value, label, meaning, spikes: &[(f32, f32)]| Channel {
        label,
        source: (value, "SCT", meaning),
        unit: MICROVOLT,
        samples: sample(FREQUENCY, |time| {
            let spike = |&(at, height): &(f32, f32)| {
                let phase = (time - at) / 0.004;
                height * phase * (-phase * phase / 2.0).exp()
            };
            spikes.iter().map(spike).sum()
        }),
    };
    let channels = vec![
        skin("2:2", "II", "Lead II", LEAD_II),
        skin("2:3", "V1", "Lead V1", LEAD_V1),
        catheter("128591008", "HRA", "High right atrium", &[(0.13, 1500.0)]),
        catheter(
            "345000",
            "HIS",
            "Atrioventricular bundle",
            &[(0.16, 600.0), (0.2, 400.0), (0.26, 900.0)],
        ),
        catheter(
            "90219004",
            "CS",
            "Coronary sinus",
            &[(0.19, 1200.0), (0.29, 500.0)],
        ),
        catheter(
            "128565007",
            "RVA",
            "Apex of right ventricle",
            &[(0.255, 2500.0)],
        ),
    ];
    let class = uids::CARDIAC_ELECTROPHYSIOLOGY_WAVEFORM_STORAGE;
    waveform(exam, class, "INTRACARDIAC", FREQUENCY, channels)
}
