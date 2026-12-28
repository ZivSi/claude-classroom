use classroom_core::markdown::{parts, Block, Part};

fn part(block: Block, mark: &str, text: &str) -> Part {
    Part { block, mark: mark.into(), text: text.into() }
}

#[test]
fn a_file_looks_like_its_page() {
    let file = "# My **shop**\n\nRun `cargo **test**` in\nthe [app](https://x.y/z) folder.\n\n- One\n  goes on\n  - Two\n1. First\n- [x] Done\n\n> Be\n> kind\n\n\
                ```sh\nls -la\n\n# no heading\n```\nEnd\n---\n| a | b |\n|---|:-:|\n| 1 | **2** |\n#hash\n\n*Not* here, 2 * 3 and 2*3.";
    let want = vec![
        part(Block::Heading(1), "", "My shop"),
        part(Block::Plain, "", "Run cargo **test** in the app folder."),
        part(Block::Item(0), "•", "One goes on"),
        part(Block::Item(1), "•", "Two"),
        part(Block::Item(0), "1.", "First"),
        part(Block::Item(0), "☑", "Done"),
        part(Block::Quote, "", "Be kind"),
        part(Block::Code, "", "ls -la\n\n# no heading"),
        part(Block::Plain, "", "End"),
        part(Block::Code, "", "a  ·  b\n1  ·  2"),
        part(Block::Plain, "", "#hash"),
        part(Block::Plain, "", "Not here, 2 * 3 and 2*3."),
    ];
    assert_eq!(want, parts(file));
}

#[test]
fn no_file_breaks_it() {
    for odd in ["", "\r\n\r\n", "[", "[a](", "[é](x", "é# x", "###", "####### x", "```", "~~~\n```\n", "`", "**", ">", "|", "- ", "1.", "１. x", "- [ ]", "[[a](b)](c)", "\u{200d}\u{feff}# x"] {
        parts(odd);
        parts(&odd.repeat(3));
    }
    let long = parts(&"word\n".repeat(200));
    assert!(long.len() == 4, "a long one comes in pieces");
}
