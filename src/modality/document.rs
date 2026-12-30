//! Documents: PDFs within DICOM objects. They never name the patient; the DICOM tags do.

use dicom_core::{DataElement, PrimitiveValue, VR};
use dicom_dictionary_std::{tags, uids};

use super::{Elements, acquired, kind_of};
use crate::mpps::{SIMULATED, sequence, text};
use crate::scu::reference;
use crate::workflow::Exam;

/// A PDF of one page with these lines, the first of them large. ASCII only.
fn page(lines: &[String]) -> Vec<u8> {
    let mut content = String::from("BT /F1 48 Tf 72 720 Td 28 TL");
    for (i, line) in lines.iter().enumerate() {
        let line = line.replace('\\', "\\\\").replace('(', "\\(");
        let line = line.replace(')', "\\)");
        content += &format!(" ({line}) Tj T*");
        if i == 0 {
            content += " /F1 14 Tf";
        }
    }
    content += " ET";
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".into(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".into(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents 4 0 R \
         /Resources << /Font << /F1 5 0 R >> >> >>"
            .into(),
        format!(
            "<< /Length {} >>\nstream\n{content}\nendstream",
            content.len()
        ),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_owned(),
    ];
    let mut pdf = String::from("%PDF-1.4\n");
    let mut table = format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
    for (i, object) in objects.iter().enumerate() {
        table += &format!("{:010} 00000 n \n", pdf.len());
        pdf += &format!("{} 0 obj\n{object}\nendobj\n", i + 1);
    }
    let start = pdf.len();
    pdf += &table;
    pdf += &format!(
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{start}\n%%EOF\n",
        objects.len() + 1
    );
    pdf.into_bytes()
}

fn encapsulated(exam: &Exam, title: &str) -> Elements {
    let (date, time) = (&exam.date, &exam.time);
    let pdf = page(&[
        SIMULATED.into(),
        title.into(),
        format!("Station {}", exam.station),
        format!("Date {date}, time {time}"),
        "Made by a test program. It says nothing about any patient.".into(),
    ]);
    let length = PrimitiveValue::from(pdf.len() as u32);
    vec![
        text(tags::SOP_CLASS_UID, VR::UI, uids::ENCAPSULATED_PDF_STORAGE),
        text(tags::MODALITY, VR::CS, "DOC"),
        text(tags::CONVERSION_TYPE, VR::CS, "SYN"),
        acquired(exam),
        text(tags::BURNED_IN_ANNOTATION, VR::CS, "NO"),
        text(tags::DOCUMENT_TITLE, VR::ST, SIMULATED),
        DataElement::empty(tags::CONCEPT_NAME_CODE_SEQUENCE, VR::SQ),
        text(
            tags::MIME_TYPE_OF_ENCAPSULATED_DOCUMENT,
            VR::LO,
            "application/pdf",
        ),
        DataElement::new(tags::ENCAPSULATED_DOCUMENT_LENGTH, VR::UL, length),
        DataElement::new(
            tags::ENCAPSULATED_DOCUMENT,
            VR::OB,
            PrimitiveValue::from(pdf),
        ),
    ]
}

/// A document of its own, such as a scanned letter.
pub(super) fn pdf(exam: &Exam, number: usize) -> Elements {
    encapsulated(exam, &format!("Document {number}"))
}

/// What the device prints about the exam.
pub(super) fn report(exam: &Exam) -> Elements {
    let kind = kind_of(&exam.modality());
    let mut document = encapsulated(exam, &format!("Report: {}", kind.name));
    let sources = exam.own_images();
    let sources = sources.map(|i| reference(&i.sop_class, &i.sop_instance));
    document.push(sequence(tags::SOURCE_INSTANCE_SEQUENCE, sources.collect()));
    document
}
