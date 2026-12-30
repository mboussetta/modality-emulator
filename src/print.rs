//! Basic Print Management (DICOM PS3.4, annex H): images on film or paper.

use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use dicom_core::{DataElement, PrimitiveValue, Tag, VR};
use dicom_dictionary_std::{tags, uids};
use dicom_object::open_file;

use crate::dimse::{
    Dataset, Operation, UNCOMPRESSED, decode_data, encode_data, request, u16_of, uid_of,
};
use crate::mpps::{SIMULATED, sequence, text};
use crate::scu::{Link, Peer, connect_for, reference};
use crate::workflow::new_uid;

/// Columns and rows of images on a film, by increasing number.
const LAYOUTS: [(usize, usize); 6] = [(1, 1), (1, 2), (2, 2), (2, 3), (3, 4), (4, 5)];
const PER_FILM: usize = 20;

/// What went to the printer.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Printed {
    pub images: usize,
    pub films: usize,
}

/// An image as a printer takes it: 8 bits, and red, green and blue one after the other.
struct Picture {
    rows: u16,
    columns: u16,
    is_colour: bool,
    /// Height to width of a pixel, as a printer wants it. `None` if they are the same.
    aspect: Option<String>,
    pixels: Vec<u8>,
}

/// Prints the first frame of each file. Those in colour go on films of their own.
pub fn print<P: AsRef<Path>>(calling: &str, printer: &Peer, files: &[P]) -> Result<Printed> {
    ensure!(!files.is_empty(), "there are no images to print");
    // all of them first, so that a file that cannot be printed costs no film
    let pictures = files.iter().map(|file| {
        let object = open_file(file)?;
        ensure!(
            UNCOMPRESSED.contains(&object.meta().transfer_syntax()),
            "compressed images cannot be printed"
        );
        render(&object)
    });
    let pictures = pictures.collect::<Result<Vec<Picture>>>()?;
    let (colour, grey): (Vec<_>, Vec<_>) = pictures.iter().partition(|p| p.is_colour);
    let mut printed = Printed::default();
    for pictures in [grey, colour] {
        if !pictures.is_empty() {
            let result = print_alike(calling, printer, &pictures, &mut printed);
            result.map_err(|error| match printed.images {
                0 => error,
                // whoever tries again pays for these a second time
                some => error.context(format!(
                    "only {some} of {} images were printed",
                    files.len()
                )),
            })?;
        }
    }
    Ok(printed)
}

/// Prints images that are all grey, or all in colour.
fn print_alike(
    calling: &str,
    printer: &Peer,
    pictures: &[&Picture],
    printed: &mut Printed,
) -> Result<()> {
    let (service, kind) = if pictures[0].is_colour {
        (uids::BASIC_COLOR_PRINT_MANAGEMENT_META, "colour")
    } else {
        (uids::BASIC_GRAYSCALE_PRINT_MANAGEMENT_META, "greyscale")
    };
    let link = connect_for(calling, printer, service);
    let mut session = Session(link.with_context(|| format!("cannot print in {kind}"))?);
    let status = session.call(Operation::NGet, uids::PRINTER, uids::PRINTER_INSTANCE, None)?;
    let value = |tag| status.1.get(tag).and_then(|e| e.to_str().ok());
    if value(tags::PRINTER_STATUS).is_some_and(|status| status.trim() == "FAILURE") {
        let reason = value(tags::PRINTER_STATUS_INFO).unwrap_or_default();
        bail!(
            "the printer is out of order: {}",
            reason.trim().replace(char::is_control, "?")
        );
    }
    let film_session = session.create(
        uids::BASIC_FILM_SESSION,
        Dataset::from_element_iter([
            text(tags::NUMBER_OF_COPIES, VR::IS, "1"),
            text(tags::PRINT_PRIORITY, VR::CS, "MED"),
            text(tags::FILM_SESSION_LABEL, VR::LO, SIMULATED),
        ]),
    )?;
    for pictures in pictures.chunks(PER_FILM) {
        session.print_film(&film_session.0, pictures)?;
        printed.films += 1;
        printed.images += pictures.len();
    }
    // it is printed, whatever happens to the goodbye
    let uid = film_session.0.as_str();
    let _ = session.call(Operation::NDelete, uids::BASIC_FILM_SESSION, uid, None);
    let _ = session.0.0.association.release();
    Ok(())
}

/// The connection with a printer.
struct Session(Link);

impl Session {
    /// Sends one request. Gives the instance UID that the printer has chosen, if it has, and what
    /// it answers.
    fn call(
        &mut self,
        operation: Operation,
        class: &str,
        sop_instance: &str,
        data: Option<&Dataset>,
    ) -> Result<(Option<String>, Dataset)> {
        let (connection, context_id, syntax) = &mut self.0;
        let mut command = request(
            operation,
            connection.next_message_id(),
            class,
            Some(sop_instance),
        );
        if matches!(operation, Operation::NAction) {
            command.put(short(tags::ACTION_TYPE_ID, 1));
        }
        let data = data.map(|data| encode_data(data, syntax)).transpose()?;
        let prints = matches!(operation, Operation::NAction);
        let answer = connection.call(*context_id, &command, data.as_deref());
        let answer = answer.with_context(|| {
            if prints {
                "the printer did not answer, so one more film may be printed"
            } else {
                "no answer from the printer"
            }
        })?;
        let confirmed = connection.confirm_reports();
        let status = u16_of(&answer.command, tags::STATUS)?;
        // the others come with a remark, such as that the image was made smaller
        ensure!(
            matches!(status, 0 | 0x0107 | 0x0116) || status >> 12 == 0xB,
            "the printer refused {} with status {status:04X}H",
            match operation {
                Operation::NGet => "to give its state",
                Operation::NSet => "an image",
                Operation::NAction => "to print",
                _ => "the film",
            }
        );
        if !prints {
            confirmed?; // a film that is out is out, and the next request will fail
        }
        let uid = uid_of(&answer.command, tags::AFFECTED_SOP_INSTANCE_UID).ok();
        // the others may repeat what they were sent, which can be a whole image
        let is_wanted = matches!(operation, Operation::NGet) || class == uids::BASIC_FILM_BOX;
        let data = answer.data.filter(|_| is_wanted && !prints);
        let data = data.map(|data| decode_data(&data, syntax));
        Ok((uid, data.transpose()?.unwrap_or_else(Dataset::new_empty)))
    }

    fn create(&mut self, class: &str, data: Dataset) -> Result<(String, Dataset)> {
        let own = new_uid();
        let (uid, data) = self.call(Operation::NCreate, class, &own, Some(&data))?;
        Ok((uid.unwrap_or(own), data))
    }

    fn print_film(&mut self, film_session: &str, pictures: &[&Picture]) -> Result<()> {
        let mut layouts = LAYOUTS.into_iter();
        let layout = layouts.find(|(columns, rows)| columns * rows >= pictures.len());
        let (columns, rows) = layout.context("too many images for one film")?;
        let film_session = reference(uids::BASIC_FILM_SESSION, film_session);
        let film = Dataset::from_element_iter([
            text(
                tags::IMAGE_DISPLAY_FORMAT,
                VR::ST,
                &format!("STANDARD\\{columns},{rows}"),
            ),
            text(tags::FILM_ORIENTATION, VR::CS, "PORTRAIT"),
            sequence(tags::REFERENCED_FILM_SESSION_SEQUENCE, vec![film_session]),
        ]);
        let (film, answer) = self.create(uids::BASIC_FILM_BOX, film)?;
        let boxes = answer.get(tags::REFERENCED_IMAGE_BOX_SEQUENCE);
        let boxes = boxes.and_then(|e| e.items()).unwrap_or_default();
        ensure!(
            boxes.len() >= pictures.len(),
            "the printer has made a film with too little room"
        );
        for (i, (place, picture)) in boxes.iter().zip(pictures).enumerate() {
            let class = uid_of(place, tags::REFERENCED_SOP_CLASS_UID)?;
            let uid = uid_of(place, tags::REFERENCED_SOP_INSTANCE_UID)?;
            let image = picture.at(i as u16 + 1);
            self.call(Operation::NSet, &class, &uid, Some(&image))?;
        }
        self.call(Operation::NAction, uids::BASIC_FILM_BOX, &film, None)?;
        Ok(())
    }
}

fn short(tag: Tag, value: u16) -> DataElement<Dataset> {
    DataElement::new(tag, VR::US, PrimitiveValue::from(value))
}

impl Picture {
    /// The image box with this picture, at this place on the film.
    fn at(&self, position: u16) -> Dataset {
        let (samples, photometric, tag) = if self.is_colour {
            (3, "RGB", tags::BASIC_COLOR_IMAGE_SEQUENCE)
        } else {
            (1, "MONOCHROME2", tags::BASIC_GRAYSCALE_IMAGE_SEQUENCE)
        };
        let mut pixels = self.pixels.clone();
        if !pixels.len().is_multiple_of(2) {
            pixels.push(0);
        }
        let mut image = Dataset::from_element_iter([
            short(tags::SAMPLES_PER_PIXEL, samples),
            text(tags::PHOTOMETRIC_INTERPRETATION, VR::CS, photometric),
            short(tags::ROWS, self.rows),
            short(tags::COLUMNS, self.columns),
            short(tags::BITS_ALLOCATED, 8),
            short(tags::BITS_STORED, 8),
            short(tags::HIGH_BIT, 7),
            short(tags::PIXEL_REPRESENTATION, 0),
            DataElement::new(tags::PIXEL_DATA, VR::OW, PrimitiveValue::U8(pixels.into())),
        ]);
        if self.is_colour {
            image.put(short(tags::PLANAR_CONFIGURATION, 1));
        }
        if let Some(aspect) = &self.aspect {
            image.put(text(tags::PIXEL_ASPECT_RATIO, VR::IS, aspect));
        }
        Dataset::from_element_iter([
            short(tags::IMAGE_BOX_POSITION, position),
            sequence(tag, vec![image]),
        ])
    }
}

/// The numbers in an element, or `None` for what is not one.
fn decimals(element: &DataElement<Dataset>) -> impl Iterator<Item = Option<f64>> {
    let text = element.to_str().unwrap_or_default().into_owned();
    let values: Vec<_> = text.split('\\').map(|v| v.trim().parse().ok()).collect();
    values.into_iter()
}

/// The height of a pixel to its width, unless it is a square.
fn aspect(object: &Dataset) -> Option<String> {
    let first =
        |object: &Dataset, tag| -> Option<Dataset> { object.get(tag)?.items()?.first().cloned() };
    let shared = first(object, tags::SHARED_FUNCTIONAL_GROUPS_SEQUENCE);
    let measures = shared.and_then(|s| first(&s, tags::PIXEL_MEASURES_SEQUENCE));
    let sizes = [
        object.get(tags::PIXEL_ASPECT_RATIO),
        object.get(tags::PIXEL_SPACING),
        object.get(tags::IMAGER_PIXEL_SPACING),
        object.get(tags::NOMINAL_SCANNED_PIXEL_SPACING),
        measures.as_ref().and_then(|m| m.get(tags::PIXEL_SPACING)),
    ];
    let size = sizes.into_iter().flatten().next()?;
    let mut sizes = decimals(size);
    let (height, width) = (sizes.next()??, sizes.next()??);
    let ratio = (height / width * 1000.0).round();
    let is_possible = height > 0.0 && width > 0.0 && (1.0..=1_000_000.0).contains(&ratio);
    (is_possible && ratio != 1000.0).then(|| format!("{ratio}\\1000"))
}

/// The first frame as somebody would see it on a screen.
fn render(object: &Dataset) -> Result<Picture> {
    let number = |tag| -> Result<u16> {
        let element = object.get(tag).context("this is not an image")?;
        Ok(element.to_int()?)
    };
    // the first one, where several are possible
    let decimal = |tag| {
        let first = decimals(object.get(tag)?).next()?;
        first.filter(|v| v.is_finite())
    };
    let (rows, columns) = (number(tags::ROWS)?, number(tags::COLUMNS)?);
    let allocated = number(tags::BITS_ALLOCATED)?;
    let samples = usize::from(number(tags::SAMPLES_PER_PIXEL)?);
    let photometric = object.element(tags::PHOTOMETRIC_INTERPRETATION)?.to_str()?;
    let photometric = photometric.trim();
    let area = usize::from(rows) * usize::from(columns);
    let data = object.get(tags::PIXEL_DATA).context("no pixels")?;
    let data = data.to_bytes()?;
    let data = data
        .get(..area * samples * usize::from(allocated / 8))
        .context("some pixels are missing")?;
    ensure!(area > 0, "the image has no size");
    let pixels = match (photometric, samples, allocated) {
        ("RGB" | "YBR_FULL", 3, 8) => {
            let planar = object.get(tags::PLANAR_CONFIGURATION);
            let planar = planar.is_some_and(|e| e.to_int().is_ok_and(|v: u16| v == 1));
            let sample = |pixel: usize, sample: usize| {
                data[if planar {
                    sample * area + pixel
                } else {
                    3 * pixel + sample
                }]
            };
            let mut planes = vec![0; 3 * area];
            for pixel in 0..area {
                let mut colour = [0, 1, 2].map(|s| sample(pixel, s));
                if photometric == "YBR_FULL" {
                    colour = rgb(colour);
                }
                for (plane, value) in colour.into_iter().enumerate() {
                    planes[plane * area + pixel] = value;
                }
            }
            planes
        }
        ("MONOCHROME1" | "MONOCHROME2", 1, 8 | 16) => {
            let (stored, high) = (number(tags::BITS_STORED)?, number(tags::HIGH_BIT)?);
            ensure!(
                (1..=allocated).contains(&stored) && (stored - 1..allocated).contains(&high),
                "impossible pixels"
            );
            let is_signed = number(tags::PIXEL_REPRESENTATION)? == 1;
            let slope = decimal(tags::RESCALE_SLOPE).unwrap_or(1.0);
            let intercept = decimal(tags::RESCALE_INTERCEPT).unwrap_or(0.0);
            let value = |raw: u16| {
                // moves the highest bit to the top, and then the lowest to the bottom
                let top = raw << (15 - high);
                let value = if is_signed {
                    f64::from(top as i16 >> (16 - stored))
                } else {
                    f64::from(top >> (16 - stored))
                };
                value * slope + intercept
            };
            let values: Vec<f64> = if allocated == 8 {
                data.iter().map(|&b| value(b.into())).collect()
            } else {
                let pairs = data.as_chunks::<2>().0.iter();
                // the library gives them in the order of this computer
                pairs
                    .map(|p| value(u16::from_ne_bytes([p[0], p[1]])))
                    .collect()
            };
            let window = decimal(tags::WINDOW_CENTER).zip(decimal(tags::WINDOW_WIDTH));
            let (low, high) = match window {
                Some((centre, width)) => {
                    let half = ((width - 1.0) / 2.0).max(0.5);
                    (centre - 0.5 - half, centre - 0.5 + half)
                }
                None => values.iter().fold((f64::MAX, f64::MIN), |(low, high), &v| {
                    (low.min(v), high.max(v))
                }),
            };
            let range = if high > low { high - low } else { 1.0 };
            let inverted = photometric == "MONOCHROME1";
            let shade = |v: &f64| {
                let shade = (((v - low) / range).clamp(0.0, 1.0) * 255.0).round() as u8;
                if inverted { 255 - shade } else { shade }
            };
            values.iter().map(shade).collect()
        }
        _ => bail!("images with these colours cannot be printed: {photometric}, {allocated} bits"),
    };
    Ok(Picture {
        rows,
        columns,
        is_colour: samples == 3,
        aspect: aspect(object),
        pixels,
    })
}

/// From YBR_FULL (DICOM PS3.3, C.7.6.3.1.2).
fn rgb([y, cb, cr]: [u8; 3]) -> [u8; 3] {
    let (y, cb, cr) = (f32::from(y), f32::from(cb) - 128.0, f32::from(cr) - 128.0);
    [
        y + 1.402 * cr,
        y - 0.344_136 * cb - 0.714_136 * cr,
        y + 1.772 * cb,
    ]
    .map(|v| v.round() as u8) // a cast from f32 stays within 0 and 255
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(photometric: &str, bits: [u16; 3], signed: bool, pixels: PrimitiveValue) -> Dataset {
        let samples = if photometric.starts_with("MONO") {
            1
        } else {
            3
        };
        Dataset::from_element_iter([
            short(tags::ROWS, 1),
            short(tags::COLUMNS, 3),
            short(tags::SAMPLES_PER_PIXEL, samples),
            text(tags::PHOTOMETRIC_INTERPRETATION, VR::CS, photometric),
            short(tags::BITS_ALLOCATED, bits[0]),
            short(tags::BITS_STORED, bits[1]),
            short(tags::HIGH_BIT, bits[2]),
            short(tags::PIXEL_REPRESENTATION, signed.into()),
            DataElement::new(tags::PIXEL_DATA, VR::OW, pixels),
        ])
    }

    fn words(values: [i16; 3]) -> PrimitiveValue {
        PrimitiveValue::U16(values.map(|v| v as u16).as_slice().into())
    }

    #[test]
    fn grey_values_become_what_a_screen_shows() {
        let shades = |object: &Dataset| render(object).unwrap().pixels;
        // without a window: from the lowest value to the highest
        let mut ct = image("MONOCHROME2", [16, 16, 15], true, words([-1000, 0, 1000]));
        assert_eq!(shades(&ct), [0, 128, 255]);
        ct.put(text(tags::RESCALE_INTERCEPT, VR::DS, "40"));
        ct.put(text(tags::RESCALE_SLOPE, VR::DS, "1"));
        ct.put(text(tags::WINDOW_CENTER, VR::DS, "40\\400"));
        ct.put(text(tags::WINDOW_WIDTH, VR::DS, "4000\\400"));
        assert_eq!(shades(&ct), [64, 128, 191]);
        let film = image("MONOCHROME1", [16, 12, 11], false, words([0, 4095, 4095]));
        assert_eq!(shades(&film), [255, 0, 0]);
        // 12 bits at the top of 16, with something else below them
        let shifted = image(
            "MONOCHROME2",
            [16, 12, 15],
            false,
            words([0x000F, 0x7FF0, -16]),
        );
        assert_eq!(shades(&shifted), [0, 127, 255]);
        let flat = image("MONOCHROME2", [16, 16, 15], false, words([5, 5, 5]));
        assert_eq!(shades(&flat), [0, 0, 0]);
    }

    #[test]
    fn colours_are_sent_one_after_the_other() {
        let red_green_blue = [255_u8, 0, 0, 0, 255, 0, 0, 0, 255];
        let pixels = PrimitiveValue::U8(red_green_blue.as_slice().into());
        let picture = render(&image("RGB", [8, 8, 7], false, pixels)).unwrap();
        assert!(picture.is_colour);
        assert_eq!(picture.pixels, [255, 0, 0, 0, 255, 0, 0, 0, 255]);
        let two = [255_u8, 0, 0, 255, 0, 0, 0, 0, 255];
        let pixels = PrimitiveValue::U8(two.as_slice().into());
        let picture = render(&image("RGB", [8, 8, 7], false, pixels)).unwrap();
        assert_eq!(picture.pixels, [255, 255, 0, 0, 0, 0, 0, 0, 255]);
        assert_eq!(rgb([76, 85, 255]), [254, 0, 0]);
    }

    #[test]
    fn pixels_that_are_not_square_say_so() {
        let shape = |tag, value: &str| {
            let mut object = image("MONOCHROME2", [16, 16, 15], false, words([0, 1, 2]));
            object.put(text(tag, VR::DS, value));
            let sent = render(&object).unwrap().at(1);
            let sent = &sent.get(tags::BASIC_GRAYSCALE_IMAGE_SEQUENCE).unwrap();
            let ratio = sent.items().unwrap()[0].get(tags::PIXEL_ASPECT_RATIO);
            ratio.map(|e| e.to_str().unwrap().into_owned())
        };
        assert_eq!(shape(tags::PIXEL_SPACING, "0.5\\0.5"), None);
        let ratio = Some("333\\1000".to_owned());
        assert_eq!(shape(tags::PIXEL_SPACING, "0.004\\0.012"), ratio);
        assert_eq!(shape(tags::PIXEL_ASPECT_RATIO, "1\\3"), ratio);
        for bad in ["0\\0", "-1\\1", "1", "1e300\\1e-300"] {
            assert_eq!(shape(tags::PIXEL_SPACING, bad), None, "{bad}");
        }
        // most newer kinds have it for all their frames together
        let mut object = image("MONOCHROME2", [16, 16, 15], false, words([0, 1, 2]));
        let measures = Dataset::from_element_iter([text(tags::PIXEL_SPACING, VR::DS, "2\\1")]);
        let measures = sequence(tags::PIXEL_MEASURES_SEQUENCE, vec![measures]);
        let groups = Dataset::from_element_iter([measures]);
        let shared = tags::SHARED_FUNCTIONAL_GROUPS_SEQUENCE;
        object.put(sequence(shared, vec![groups]));
        assert_eq!(render(&object).unwrap().aspect.unwrap(), "2000\\1000");
    }

    #[test]
    fn what_cannot_be_printed_is_an_error() {
        let short_of_pixels = PrimitiveValue::U8([0_u8, 1].as_slice().into());
        for object in [
            image("MONOCHROME2", [16, 16, 15], false, short_of_pixels),
            image("MONOCHROME2", [16, 12, 3], false, words([0, 0, 0])),
            image("MONOCHROME2", [16, 0, 15], false, words([0, 0, 0])),
            image("MONOCHROME2", [32, 32, 31], false, words([0, 0, 0])),
            image("PALETTE COLOR", [8, 8, 7], false, words([0, 0, 0])),
            Dataset::new_empty(),
        ] {
            assert!(render(&object).is_err());
        }
    }
}
