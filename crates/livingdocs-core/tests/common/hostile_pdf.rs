//! PDFs built to exhaust the reader: a decompression bomb, forms and page parents that refer to
//! themselves, and far too many pages. Built in memory with lopdf, so no fixture file holds a
//! bomb.

use lopdf::{Dictionary, Document, Object, ObjectId, SaveOptions, Stream, dictionary};

const MEBIBYTE: usize = 1024 * 1024;

/// One page whose content stream inflates to `inflated_mebibytes` of blanks from a few kilobytes.
pub fn flate_bomb(inflated_mebibytes: usize) -> Vec<u8> {
    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let mut content = Stream::new(dictionary! {}, vec![b' '; inflated_mebibytes * MEBIBYTE]);
    content.compress().unwrap();
    let content_id = doc.add_object(content);
    let page_id = doc.add_object(dictionary! {
        "Type" => "Page",
        "Parent" => pages_id,
        "MediaBox" => media_box(),
        "Contents" => content_id,
    });
    finish(doc, pages_id, vec![page_id])
}

/// One page drawing a form whose own resources draw the same form again, without end.
pub fn self_referencing_form() -> Vec<u8> {
    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let form_id = doc.new_object_id();
    let form = Stream::new(
        dictionary! {
            "Type" => "XObject",
            "Subtype" => "Form",
            "BBox" => media_box(),
            "Resources" => dictionary! { "XObject" => dictionary! { "X" => form_id } },
        },
        b"/X Do".to_vec(),
    );
    doc.objects.insert(form_id, Object::Stream(form));
    let content_id = doc.add_object(Stream::new(dictionary! {}, b"/X Do".to_vec()));
    let page_id = doc.add_object(dictionary! {
        "Type" => "Page",
        "Parent" => pages_id,
        "MediaBox" => media_box(),
        "Resources" => dictionary! { "XObject" => dictionary! { "X" => form_id } },
        "Contents" => content_id,
    });
    finish(doc, pages_id, vec![page_id])
}

/// One page without a media box whose parent is its own parent, so nothing inherited is ever found.
pub fn parent_loop() -> Vec<u8> {
    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let knot_id = doc.new_object_id();
    doc.objects.insert(
        knot_id,
        Object::Dictionary(dictionary! { "Type" => "Pages", "Parent" => knot_id, "Kids" => Vec::<Object>::new(), "Count" => 0 }),
    );
    let content_id = doc.add_object(Stream::new(dictionary! {}, b"BT ET".to_vec()));
    let page_id = doc.add_object(dictionary! {
        "Type" => "Page",
        "Parent" => knot_id,
        "Contents" => content_id,
    });
    finish(doc, pages_id, vec![page_id])
}

/// One page drawing a chain of `levels` forms, each drawing the next twice, down to a form of
/// `leaf_kibibytes` of blanks: every stream is small, but the page draws the leaf 2^levels times.
pub fn fanned_out_forms(levels: usize, leaf_kibibytes: usize) -> Vec<u8> {
    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let mut leaf = Stream::new(form_dict(None), vec![b' '; leaf_kibibytes * 1024]);
    leaf.compress().unwrap();
    let mut next = doc.add_object(leaf);
    for _ in 0..levels {
        next = doc.add_object(Stream::new(
            form_dict(Some(next)),
            b"/N Do /N Do\n".to_vec(),
        ));
    }
    let content_id = doc.add_object(Stream::new(dictionary! {}, b"/N Do\n".to_vec()));
    let page_id = doc.add_object(dictionary! {
        "Type" => "Page",
        "Parent" => pages_id,
        "MediaBox" => media_box(),
        "Resources" => dictionary! { "XObject" => dictionary! { "N" => next } },
        "Contents" => content_id,
    });
    finish(doc, pages_id, vec![page_id])
}

/// One page drawing an empty form `count` times: nothing inflates, but every drawing is work.
pub fn many_empty_draws(count: usize) -> Vec<u8> {
    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let form_id = doc.add_object(Stream::new(form_dict(None), Vec::new()));
    let mut content = Stream::new(dictionary! {}, b"/E Do\n".repeat(count));
    content.compress().unwrap();
    let content_id = doc.add_object(content);
    let page_id = doc.add_object(dictionary! {
        "Type" => "Page",
        "Parent" => pages_id,
        "MediaBox" => media_box(),
        "Resources" => dictionary! { "XObject" => dictionary! { "E" => form_id } },
        "Contents" => content_id,
    });
    finish(doc, pages_id, vec![page_id])
}

/// One page and `count` strings of a mebibyte each, packed one per compressed object stream: no
/// single stream is large, but all of them together are held in memory once loaded.
pub fn packed_strings(count: usize) -> Vec<u8> {
    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    for _ in 0..count {
        doc.add_object(Object::string_literal(vec![b'A'; MEBIBYTE]));
    }
    let content_id = doc.add_object(Stream::new(dictionary! {}, b"BT ET".to_vec()));
    let page_id = doc.add_object(dictionary! {
        "Type" => "Page",
        "Parent" => pages_id,
        "MediaBox" => media_box(),
        "Contents" => content_id,
    });
    let options = SaveOptions::builder()
        .use_object_streams(true)
        .use_xref_streams(true)
        .max_objects_per_stream(1)
        .compression_level(9)
        .build();
    finish_with(doc, pages_id, vec![page_id], Some(options))
}

fn form_dict(draws: Option<ObjectId>) -> Dictionary {
    let mut dict = dictionary! {
        "Type" => "XObject",
        "Subtype" => "Form",
        "BBox" => media_box(),
    };
    if let Some(next) = draws {
        dict.set(
            "Resources",
            dictionary! { "XObject" => dictionary! { "N" => next } },
        );
    }
    dict
}

/// `count` empty pages.
pub fn many_pages(count: usize) -> Vec<u8> {
    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let content_id = doc.add_object(Stream::new(dictionary! {}, b"BT ET".to_vec()));
    let kids = (0..count)
        .map(|_| {
            doc.add_object(dictionary! {
                "Type" => "Page",
                "Parent" => pages_id,
                "MediaBox" => media_box(),
                "Contents" => content_id,
            })
        })
        .collect();
    finish(doc, pages_id, kids)
}

fn media_box() -> Vec<Object> {
    vec![0.into(), 0.into(), 612.into(), 792.into()]
}

fn finish(doc: Document, pages_id: ObjectId, kids: Vec<ObjectId>) -> Vec<u8> {
    finish_with(doc, pages_id, kids, None)
}

fn finish_with(
    mut doc: Document,
    pages_id: ObjectId,
    kids: Vec<ObjectId>,
    options: Option<SaveOptions>,
) -> Vec<u8> {
    let count = kids.len() as u32;
    let pages: Dictionary = dictionary! {
        "Type" => "Pages",
        "Kids" => kids.into_iter().map(Object::Reference).collect::<Vec<_>>(),
        "Count" => count,
    };
    doc.objects.insert(pages_id, Object::Dictionary(pages));
    let catalog_id = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
    doc.trailer.set("Root", catalog_id);
    let mut bytes = Vec::new();
    match options {
        Some(options) => doc.save_with_options(&mut bytes, options).unwrap(),
        None => doc.save_to(&mut bytes).map(|_| ()).unwrap(),
    }
    bytes
}
