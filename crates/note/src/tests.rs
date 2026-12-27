use super::paint::{Picture, Place, MOST, ROW, WIDTH};
use super::*;
use classroom_core::{Question, MINUTE};
use classroom_gfx::{Point, Surface};

fn waiting(key: &str, activity: &str) -> Session {
    let question = Question { agent: String::new(), call: "c".into(), at: 1, activity: Some(activity.into()), action: None, error: None, reply: false };
    Session { session_id: key.into(), folder: format!("/work/{key}"), activity: activity.into(), task: "Fix the login page".into(), status: SessionStatus::NeedsYou, questions: vec![question], last_seen: 5, ..Session::default() }
}

fn failed(key: &str) -> Session {
    let mut s = waiting(key, "");
    s.questions[0].error = Some("The usage limit is reached".into());
    s
}

fn show(notes: &Notes, all: &[Session]) {
    let all: Vec<_> = all.iter().cloned().map(Arc::new).collect();
    notes.show(&all, FigureTheme::Robots, 10);
}

/// Whose notes are on the screen after a while.
fn seen(notes: &Notes) -> Vec<String> {
    notes.0.lock().due(Instant::now() + SETTLE).0.into_iter().map(|n| n.key).collect()
}

#[test]
fn a_note_stays_until_it_is_answered_or_put_away() {
    let notes = Notes::new(None, Box::new(|_| ()));
    let (a, b) = (waiting("a", "Bash: npm test"), failed("b"));
    show(&notes, &[a.clone(), b.clone(), Session { session_id: "c".into(), ..Session::default() }]);
    assert_eq!((Vec::new(), true), notes.0.lock().due(Instant::now()), "not at once: a rule may answer it");
    assert_eq!(vec!["a", "b"], seen(&notes));
    // Hours later, and with news about something else.
    show(&notes, &[b.clone(), Session { last_seen: 999, ..a.clone() }]);
    assert_eq!(vec!["a", "b"], seen(&notes), "nobody changes places");
    assert_eq!(5, notes.0.lock().all[0].note.since);
    notes.close("a");
    show(&notes, &[a.clone(), b.clone()]);
    assert_eq!(vec!["b"], seen(&notes));
    // It asks something else, or the same once more after it has worked.
    show(&notes, &[waiting("a", "Bash: rm build"), b.clone()]);
    assert_eq!(vec!["a", "b"], seen(&notes));
    notes.close("a");
    show(&notes, std::slice::from_ref(&b));
    show(&notes, &[waiting("a", "Bash: rm build"), b]);
    assert_eq!(vec!["b", "a"], seen(&notes));
    notes.close("a");
    notes.reopen("a");
    assert_eq!(2, seen(&notes).len());
    show(&notes, &[]);
    assert!(seen(&notes).is_empty());
}

#[test]
fn what_was_put_away_stays_away_after_a_restart() {
    let file = std::env::temp_dir().join(format!("classroom-notes-{}.json", std::process::id()));
    let start = || Notes::new(Some(file.clone()), Box::new(|_| ()));
    let notes = start();
    show(&notes, &[waiting("a", "x"), waiting("b", "x")]);
    notes.close("a");
    let notes = start();
    show(&notes, &[waiting("a", "x"), waiting("b", "x")]);
    assert_eq!(vec!["b"], seen(&notes));
    show(&notes, &[]);
    assert!(!file.exists());
    std::fs::write(&file, "damaged").unwrap();
    start();
    std::fs::remove_file(&file).unwrap();
}

fn picture(count: usize) -> Picture {
    let mut notes: Vec<Note> = (0..count).filter_map(|n| Note::of(&if n == 1 { failed("website") } else { waiting(&format!("project {n}"), "Bash: npm run build --workspace all && npm test") }, 10)).collect();
    let more = notes.len().saturating_sub(MOST);
    notes.truncate(MOST);
    Picture { theme: FigureTheme::Robots, notes, more }
}

#[test]
fn everything_can_be_clicked() {
    let all = picture(6);
    assert_eq!(2, all.more);
    let at = |x, y| all.at(Point::new(x, y));
    assert_eq!(Some(Place::More), at(200.0, 10.0));
    let bottom = all.height();
    assert_eq!(Some(Place::Note("project 0".into())), at(100.0, bottom - 10.0), "the first is at the bottom");
    assert_eq!(Some(Place::Close("project 0".into())), at(WIDTH - 10.0, bottom - ROW + 10.0));
    assert_eq!(Some(Place::Note("website".into())), at(100.0, bottom - ROW - 10.0));
    assert_eq!(None, at(100.0, bottom + 1.0));
    assert_eq!(None, at(-1.0, 5.0));
}

#[test]
fn it_draws_at_every_size() {
    for (count, scale) in [(1, 1.0), (3, 1.25), (6, 2.0)] {
        let all = picture(count);
        let (width, height) = ((WIDTH * scale) as u32, (all.height() * scale) as u32);
        let mut surface = Surface::new();
        all.draw(surface.begin(width, height, scale), Some(&Place::Note("website".into())), 7 * MINUTE);
        let mut pixels = vec![0; (width * height) as usize];
        surface.finish(&mut pixels, false);
        // For looking at it: CLASSROOM_PICTURES=<folder>
        if let Some(folder) = std::env::var_os("CLASSROOM_PICTURES") {
            let mut file = format!("P6 {width} {height} 255\n").into_bytes();
            file.extend(pixels.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8]));
            std::fs::write(PathBuf::from(folder).join(format!("note-{count}.ppm")), file).unwrap();
        }
        assert!(pixels.iter().filter(|p| **p != 0xFFFFFF).count() > 1000);
    }
}
