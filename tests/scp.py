"""A printer and a RIS that hears of available objects, made with pynetdicom: DCMTK has neither a
colour printer nor the latter. It also looks at who a peer says it is. Checks what it is sent against DICOM PS3.4, annexes H and R, and
writes one line per message to standard output. Usage: scp.py PORT"""

import sys

from pydicom.dataset import Dataset
from pydicom.uid import generate_uid
from pynetdicom import AE, evt
from pynetdicom.sop_class import (
    BasicColorPrintManagementMeta,
    BasicGrayscalePrintManagementMeta,
    InstanceAvailabilityNotification,
    Verification,
)

FILM_SESSION, FILM_BOX = "1.2.840.10008.5.1.1.1", "1.2.840.10008.5.1.1.2"
GREY_BOX, COLOUR_BOX = "1.2.840.10008.5.1.1.4", "1.2.840.10008.5.1.1.4.1"
boxes = {}


def say(*words):
    print(*words, flush=True)


def need(condition, what):
    if not condition:
        say("WRONG", what)
        raise ValueError(what)


def available(data):
    need("ReferencedPerformedProcedureStepSequence" in data, "no reference to the step")
    for step in data.ReferencedPerformedProcedureStepSequence:
        need(step.ReferencedSOPClassUID and step.ReferencedSOPInstanceUID, "step without UIDs")
        need("PerformedWorkitemCodeSequence" in step, "step without a work item")
    need(data.StudyInstanceUID, "no study")
    count = 0
    for series in data.ReferencedSeriesSequence:
        need(series.SeriesInstanceUID, "no series")
        for item in series.ReferencedSOPSequence:
            need(item.ReferencedSOPClassUID and item.ReferencedSOPInstanceUID, "no object")
            need(item.InstanceAvailability == "ONLINE", "not online")
            count += 1
    steps = len(data.ReferencedPerformedProcedureStepSequence)
    say("AVAILABLE", count, "at", item.RetrieveAETitle + ",", "steps:", steps)
    return data


def create(event):
    data, kind = event.attribute_list, event.request.AffectedSOPClassUID
    answer = Dataset()
    if kind == InstanceAvailabilityNotification:
        return 0x0000, available(data)
    if kind == FILM_SESSION:
        say("SESSION", data.NumberOfCopies)
    elif kind == FILM_BOX:
        session = data.ReferencedFilmSessionSequence[0]
        need(session.ReferencedSOPClassUID == FILM_SESSION, "a film without a session")
        need(data.ImageDisplayFormat.startswith("STANDARD\\"), "layout")
        columns, rows = map(int, data.ImageDisplayFormat.split("\\")[1].split(","))
        colour = event.context.abstract_syntax == BasicColorPrintManagementMeta
        answer.ReferencedImageBoxSequence = []
        for position in range(1, columns * rows + 1):
            item = Dataset()
            item.ReferencedSOPClassUID = COLOUR_BOX if colour else GREY_BOX
            item.ReferencedSOPInstanceUID = generate_uid()
            boxes[item.ReferencedSOPInstanceUID] = position
            answer.ReferencedImageBoxSequence.append(item)
        say("FILM", data.ImageDisplayFormat)
    else:
        need(False, f"creates {kind}")
    answer.SOPClassUID = kind
    answer.SOPInstanceUID = event.request.AffectedSOPInstanceUID or generate_uid()
    return 0x0000, answer


def change(event):
    data, kind = event.modification_list, event.request.RequestedSOPClassUID
    need(boxes[event.request.RequestedSOPInstanceUID] == data.ImageBoxPosition, "wrong box")
    colour = kind == COLOUR_BOX
    image = (data.BasicColorImageSequence if colour else data.BasicGrayscaleImageSequence)[0]
    need(image.SamplesPerPixel == (3 if colour else 1), "samples")
    need(image.PhotometricInterpretation == ("RGB" if colour else "MONOCHROME2"), "colours")
    need(not colour or image.PlanarConfiguration == 1, "colour by pixel")
    need((image.BitsAllocated, image.BitsStored, image.HighBit) == (8, 8, 7), "bits")
    shape = image.get("PixelAspectRatio")
    need(shape is None or shape[0] != shape[1], "square pixels need no ratio")
    size = image.Rows * image.Columns * image.SamplesPerPixel
    need(len(image.PixelData) == size + size % 2, "size of the pixels")
    need(max(image.PixelData) > 200 and min(image.PixelData) < 50, "no contrast")
    say("IMAGE", data.ImageBoxPosition, "colour" if colour else "grey")
    return 0x0000, data


def get(event):
    answer = Dataset()
    answer.PrinterStatus = "NORMAL"
    answer.PrinterStatusInfo = "NORMAL"
    return 0x0000, answer


def act(event):
    need(event.request.RequestedSOPClassUID == FILM_BOX and event.action_type == 1, "action")
    say("PRINT")
    return 0x0000, None


def delete(event):
    say("DELETE")
    return 0x0000


def user(event):
    """Asked only when the peer names a user. That user's password is their name, backwards."""
    name, password = event.primary_field.decode(), event.secondary_field.decode()
    known = event.user_id_type == 2 and password == name[::-1]
    say("USER", name, "welcome" if known else "refused")
    return known, None


ae = AE("SCP")
for service in (
    BasicGrayscalePrintManagementMeta,
    BasicColorPrintManagementMeta,
    InstanceAvailabilityNotification,
    Verification,
):
    ae.add_supported_context(service)
handlers = [
    (evt.EVT_N_CREATE, create),
    (evt.EVT_N_SET, change),
    (evt.EVT_N_GET, get),
    (evt.EVT_N_ACTION, act),
    (evt.EVT_N_DELETE, delete),
    (evt.EVT_USER_ID, user),
]
ae.start_server(("127.0.0.1", int(sys.argv[1])), evt_handlers=handlers)
