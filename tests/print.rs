//! A printer that does not do as it is told: film costs money, so the user has to know what is out.
mod common;
use common::*;

use std::sync::mpsc::{Receiver, channel};

use dicom_core::{DataElement, PrimitiveValue, VR};
use dicom_dictionary_std::{tags, uids};
use modality_emulator::dimse::{Dataset, Operation, command_field, response, uid_of};
use modality_emulator::print::{Printed, print};

/// What the printer does when it is told to print film `n`, counted from 1.
enum Action {
    Print,
    Refuse,
    HangUp,
}

/// A printer, and what it was asked for.
fn printer(state: &'static str, act: fn(usize) -> Action) -> (u16, Receiver<u16>) {
    let (sender, seen) = channel();
    let mut films = 0;
    let port = fake_peer(move |command, _| {
        let field = command_field(command).unwrap();
        sender.send(field).unwrap();
        let done = response(command, 0).unwrap();
        if field == Operation::NGet as u16 {
            let text =
                |tag, vr, value: &str| DataElement::new(tag, vr, PrimitiveValue::from(value));
            let state = Dataset::from_element_iter([
                text(tags::PRINTER_STATUS, VR::CS, state),
                text(tags::PRINTER_STATUS_INFO, VR::CS, "SUPPLY EMPTY"),
            ]);
            return vec![(done, Some(state))];
        }
        let class = uid_of(command, tags::AFFECTED_SOP_CLASS_UID).unwrap_or_default();
        if field == Operation::NCreate as u16 && class == uids::BASIC_FILM_BOX {
            return vec![film(command)];
        }
        if field == Operation::NAction as u16 {
            films += 1;
            match act(films) {
                Action::Print => {}
                Action::Refuse => return vec![(response(command, 0xC602).unwrap(), None)],
                Action::HangUp => panic!("this printer hangs up, as the test wants"),
            }
        }
        vec![(done, None)]
    });
    (port, seen)
}

/// Prints 21 images, which is one more than fit on a film.
fn print_two_films(name: &str, port: u16) -> anyhow::Result<Printed> {
    let dir = dir(name);
    let files: Vec<_> = (0..21).map(|i| ct(&dir, &format!("2.25.{i}"))).collect();
    print("CT1", &peer("PRINTER", port), &files)
}

#[test]
fn a_printer_that_is_out_of_order_gets_nothing() {
    let (port, seen) = printer("FAILURE", |_| Action::Print);
    let error = print_two_films("print-failure", port).unwrap_err();
    assert!(format!("{error:#}").contains("SUPPLY EMPTY"), "{error:#}");
    assert_eq!(operations(&seen), [Operation::NGet as u16]);
    let (port, _seen) = printer("WARNING", |_| Action::Print);
    let printed = print_two_films("print-warning", port).unwrap();
    assert_eq!((printed.images, printed.films), (21, 2));
}

#[test]
fn what_is_out_already_is_said_when_the_rest_fails() {
    let (port, _seen) = printer("NORMAL", |film| match film {
        1 => Action::Print,
        _ => Action::Refuse,
    });
    let error = format!("{:#}", print_two_films("print-second", port).unwrap_err());
    assert!(error.contains("only 20 of 21 images"), "{error}");
    assert!(error.contains("C602"), "{error}");
}

/// The film may be out even though the printer never said so.
#[test]
fn a_lost_answer_is_not_a_refusal() {
    let (port, _seen) = printer("NORMAL", |_| Action::HangUp);
    let error = format!("{:#}", print_two_films("print-lost", port).unwrap_err());
    assert!(error.contains("may be printed"), "{error}");
}
