//! Tables and where they stand.

use classroom_core::{time, Session, SessionStatus, SubAgent};
use classroom_gfx::{Point, Rect, Size, Surface};
use classroom_scene::account_table::{AccountTable, Seat};
use classroom_scene::figure::{Figure, FigureTheme};
use classroom_scene::floor_plan::{self, Layout, Which};
use classroom_scene::iso::{p3, Camera, P3};
use classroom_scene::lounge::{self, Lounge};
use classroom_scene::place::{Place, Scene};
use classroom_scene::table_shape::PITCH;
use classroom_scene::table_state::TableState;
use classroom_scene::whiteboard::Board;
use classroom_scene::{draw_order, path_finder};
use std::collections::{BTreeMap, HashSet};
use std::f64::consts::PI;
use std::rc::Rc;
use std::sync::Arc;

/// The same numbers every time, so that a failure can be repeated.
struct Random(u64);

impl Random {
    fn next(&mut self, from: usize, to: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        from + ((z ^ (z >> 31)) % (to - from) as u64) as usize
    }
    fn number(&mut self, from: usize, to: usize) -> f64 {
        self.next(from, to) as f64
    }
}

fn someone(account: &str, number: usize) -> Session {
    Session {
        machine: "PC".into(),
        session_id: format!("{account}-{number}"),
        account_id: account.into(),
        first_seen: time::now(),
        last_seen: time::now(),
        ..Session::default()
    }
}

fn table(state: TableState, count: usize, mut teams: Option<&mut Random>) -> AccountTable {
    let now = time::now();
    let sessions: Vec<Arc<Session>> = (0..count)
        .map(|i| {
            let mut s = someone(&state.account_id, i);
            s.last_sent_at = now;
            // Some have a team of agents, which needs more room.
            if let Some(random) = teams.as_deref_mut() {
                if random.next(0, 4) == 0 {
                    s.agents = (0..random.next(1, 12)).map(|a| SubAgent { id: format!("a{a}"), name: String::new(), at: now, done: false }).collect();
                }
            }
            Arc::new(s)
        })
        .collect();
    AccountTable::new(state, &sessions, &mut |s, a| Rc::new(Figure::create(FigureTheme::Robots, &format!("{}{a}", s.key()))), &HashSet::new())
}

fn invite(sofa: &mut Lounge, count: usize) {
    let guests: Vec<Arc<Session>> = (0..count).map(|i| Arc::new(someone("rests", i))).collect();
    sofa.invite(&guests, 0.0, false, &[], &mut |s, _| Rc::new(Figure::create(FigureTheme::Robots, s.key())));
}

/// Everything on the floor, one list for each place.
fn furniture(tables: &[AccountTable], sofa: &Option<Lounge>, plan: &[(Which, P3)], layout: Layout) -> Vec<Vec<Rect>> {
    let on_floor = |place: &dyn Place, floor: P3| {
        let corner = floor - place.center();
        place.footprints().iter().map(|f| f.translate(Point::new(corner.x, corner.y))).collect()
    };
    plan.iter()
        .map(|(which, floor)| match (which, sofa) {
            (Which::Table(i), _) => on_floor(&tables[*i], *floor),
            (Which::Sofa, Some(sofa)) => on_floor(sofa, *floor),
            (Which::Board, _) => {
                let mut board = Board::new();
                board.size = layout.board_size;
                on_floor(&board, *floor)
            },
            (Which::Sofa, None) => panic!("There is no sofa"),
        })
        .collect()
}

#[test]
fn tables_never_touch_while_they_grow_and_shrink() {
    let mut random = Random(1);
    for round in 0..60 {
        let mut tables: Vec<AccountTable> = (0..random.next(2, 7))
            .map(|i| {
                let before = random.next(1, 14);
                let state = table(TableState::new(&format!("a{i}")), before, Some(&mut random)).into_state();
                let after = random.next(1, 40);
                table(state, after, Some(&mut random))
            })
            .collect();
        let space = Size::new(random.number(400, 2400), random.number(200, 1300));
        let mut sofa = (random.next(0, 2) == 1).then(Lounge::new);
        // Sometimes the second corner opens meanwhile.
        if let (Some(sofa), true) = (&mut sofa, round % 3 > 0) {
            invite(sofa, 12);
        }
        let layout = floor_plan::choose(&tables, sofa.as_ref(), space, 1.25);
        for step in 0..40 {
            for t in &mut tables {
                t.grow(0.05);
            }
            if let Some(sofa) = &mut sofa {
                sofa.grow(0.05);
            }
            let places = furniture(&tables, &sofa, &floor_plan::make(&tables, sofa.as_ref(), layout), layout);
            // Nor may a table run into its own chairs, whatever way it turns.
            for own in &places[..tables.len()] {
                for (i, a) in own.iter().enumerate() {
                    for b in &own[..i] {
                        assert!(!a.deflate(0.5).intersects(b.deflate(0.5)), "round {round}, step {step}: {a:?} and {b:?} of one table");
                    }
                }
            }
            for i in 0..places.len() {
                for (a, b) in (0..i).flat_map(|j| &places[j]).flat_map(|b| places[i].iter().map(move |a| (a, b))) {
                    assert!(!a.inflate(5.0).intersects(b.inflate(5.0)), "round {round}, step {step}: {a:?} and {b:?}");
                }
            }
        }
        assert!(tables.iter().all(|t| t.state().target_columns() as f64 == t.state().columns()));
    }
}

/// How far along its part of the table someone sits.
fn along(s: &Seat) -> f64 {
    let angle = s.turn.angle() - if s.second { PI } else { 0.0 };
    s.middle.x * angle.cos() + s.middle.y * angle.sin()
}

#[test]
fn teams_never_face_each_other() {
    let mut random = Random(2);
    for round in 0..200 {
        let (before, after) = (random.next(1, 30), random.next(1, 40));
        let state = table(TableState::new("a"), before, Some(&mut random)).into_state();
        let mut table = table(state, after, Some(&mut random));
        let mut step = 0;
        while table.grow(0.05) {
            step += 1;
            assert!(step < 400, "It never comes to rest");
        }
        let width = |s: &Seat| table.state().crew(s.number).map_or(1.0, |c| c.width);
        let teams: Vec<&Seat> = table.seats().iter().filter(|s| s.has_crew).collect();
        for a in &teams {
            for b in teams.iter().filter(|b| b.wing == a.wing && b.second != a.second) {
                let apart = (along(a) - along(b)).abs() - (width(a) + width(b)) * PITCH / 2.0;
                assert!(apart >= -0.01, "round {round}: {} and {}", a.number, b.number);
            }
        }
        // Neighbours do not overlap either, and all of them are at the table.
        let mut rows: BTreeMap<(usize, bool), Vec<&Seat>> = BTreeMap::new();
        for s in table.seats() {
            rows.entry((s.wing, s.second)).or_default().push(s);
        }
        for row in rows.values_mut() {
            row.sort_by_key(|s| s.number);
            for pair in row.windows(2) {
                assert!(along(pair[1]) - along(pair[0]) >= (width(pair[0]) + width(pair[1])) * PITCH / 2.0 - 0.01);
            }
            let last = row[row.len() - 1];
            let desk = last.middle + last.turn(0.0, 80.0, 0.0);
            assert!(table.footprints().iter().any(|f| f.contains(Point::new(desk.x, desk.y))));
        }
    }
}

#[test]
fn long_tables_turn_corners_and_short_ones_stay_straight() {
    for i in 0..50 {
        let short = table(TableState::new(&format!("a{i}")), 4, None);
        assert!(short.seats().iter().all(|s| s.wing == 0));
        // Nobody sits further than three places from a corner or an end.
        let mut rows: BTreeMap<(usize, bool), usize> = BTreeMap::new();
        for s in table(TableState::new(&format!("a{i}")), 40, None).seats() {
            *rows.entry((s.wing, s.second)).or_default() += 1;
        }
        assert!(rows.values().all(|n| (1..=3).contains(n)), "{rows:?}");
    }
}

#[test]
fn what_is_nearer_is_drawn_later_from_every_side() {
    let mut random = Random(4);
    for round in 0..300 {
        let mut floor: Vec<Rect> = Vec::new();
        while floor.len() < 14 {
            let one = Rect::new(random.number(0, 1000), random.number(0, 1000), random.number(10, 500), random.number(10, 500));
            if floor.iter().all(|f| !f.intersects(one)) {
                floor.push(one);
            } else if random.next(0, 400) == 0 {
                break;
            }
        }
        let camera = Camera::new(random.number(0, 1_000_000) / 1e6 * 2.0 * PI - PI);
        let order = draw_order::sort(&floor, camera);
        let place = |i: usize| order.iter().position(|o| *o == i).expect("everything is drawn");
        assert_eq!(floor.len(), order.len());
        // On the way from a point to the viewer, there may only be things that are drawn later.
        let way = p3(camera.facing(p3(1.0, 0.0, 0.0)), camera.facing(p3(0.0, 1.0, 0.0)), 0.0).unit();
        for (i, f) in floor.iter().enumerate() {
            for step in (5..1500).step_by(5) {
                for start in [f.center(), f.top_left() + Point::new(1.0, 1.0), f.bottom_right() - Point::new(1.0, 1.0)] {
                    let at = start + Point::new(way.x, way.y) * step as f64;
                    if let Some(hit) = floor.iter().position(|f| f.contains(at)).filter(|hit| *hit != i) {
                        assert!(place(hit) > place(i), "round {round}: {:?} hides {f:?}", floor[hit]);
                    }
                }
            }
        }
    }
}

#[test]
fn walkers_find_a_way_around_everything_even_in_a_huge_room() {
    let mut random = Random(5);
    for round in 0..12 {
        let tables: Vec<AccountTable> = (0..random.next(1, 7))
            .map(|i| {
                let count = random.next(1, if round < 8 { 25 } else { 70 });
                table(TableState::new(&format!("a{i}")), count, Some(&mut random))
            })
            .collect();
        let mut sofa = Lounge::new();
        let count = if round % 2 == 0 { 9 } else { lounge::PLACES };
        invite(&mut sofa, count);
        sofa.grow(9.0);
        let guest = format!("rests-{}", random.next(0, count));
        let spot = sofa.spot_of(&guest).expect("everybody has a place");
        let sofa = Some(sofa);
        let layout = floor_plan::choose(&tables, sofa.as_ref(), Size::new(1230.0, 680.0), 1.25);
        let plan = floor_plan::make(&tables, sofa.as_ref(), layout);
        let furniture: Vec<Rect> = furniture(&tables, &sofa, &plan, layout).concat();
        let i = random.next(0, tables.len());
        let seat = &tables[i].seats()[random.next(0, tables[i].seats().len())];
        let (_, behind) = tables[i].way_out(seat.session.key()).expect("everybody has a chair");
        let rests = plan.iter().find(|p| p.0 == Which::Sofa).expect("there is a sofa").1;
        let goal = rests + lounge::SPOTS[spot].approach - lounge::CENTER;
        let way = path_finder::find(plan[i].1 + behind - tables[i].center(), goal, &furniture);
        for pair in way.windows(2) {
            for k in 0..=100 {
                let at = pair[0] + (pair[1] - pair[0]) * (k as f64 / 100.0);
                assert!(!furniture.iter().any(|f| f.deflate(2.0).contains(Point::new(at.x, at.y))), "round {round}");
            }
        }
    }
}

#[test]
fn everybody_keeps_their_seat_and_a_newcomer_takes_the_free_one() {
    let mut state = TableState::new("a");
    let mut all: Vec<Arc<Session>> = (0..5).map(|i| Arc::new(someone("a", i))).collect();
    state.seat(&all, time::now());
    assert_eq!(3, state.target_columns());
    all.remove(1);
    state.seat(&all, time::now());
    assert_eq!([0, 2, 3, 4].map(Some).to_vec(), all.iter().map(|s| state.find_seat(s.key())).collect::<Vec<_>>());
    all.push(Arc::new(someone("a", 9)));
    state.seat(&all, time::now());
    assert_eq!(Some(1), state.find_seat("a-9"));
}

#[test]
fn a_table_has_one_can_and_it_stays_where_it_is() {
    let new = |number: usize, minutes: i64, context: i64| {
        let first_seen = 1_000_000 + minutes * time::MINUTE;
        Arc::new(Session { first_seen, context: Some(context), context_size: Some(200_000), ..someone("a", number) })
    };
    let seat = |state: TableState, sessions: &[Arc<Session>]| {
        let mut figure = |s: &Session, _: &str| Rc::new(Figure::create(FigureTheme::Robots, s.key()));
        AccountTable::new(state, sessions, &mut figure, &HashSet::new()).into_state()
    };
    let owners = |state: &TableState, sessions: &[Arc<Session>]| -> Vec<usize> {
        (0..sessions.len()).filter(|i| state.has_can(sessions[*i].key())).collect()
    };
    // Nobody has earned one yet.
    let mut people = vec![new(0, 0, 10_000), new(1, 5, 20_000), new(2, 9, 30_000)];
    let state = seat(TableState::new("a"), &people);
    assert!(owners(&state, &people).is_empty());
    // Two have: it goes to the one who has been here longer.
    (people[1], people[2]) = (new(1, 5, 60_000), new(2, 9, 190_000));
    let state = seat(state, &people);
    assert_eq!(vec![1], owners(&state, &people));
    // It does not move when somebody older earns one, too.
    people[0] = new(0, 0, 100_000);
    let state = seat(state, &people);
    assert_eq!(vec![1], owners(&state, &people));
    // Only when its owner starts afresh or leaves.
    people[1] = new(1, 5, 1_000);
    let state = seat(state, &people);
    assert_eq!(vec![0], owners(&state, &people));
    people.remove(0);
    assert_eq!(vec![1], owners(&seat(state, &people), &people));
}

fn with(state: TableState, status: &[SessionStatus]) -> AccountTable {
    let one = |(i, status): (usize, &SessionStatus)| Arc::new(Session { status: *status, ..someone("a", i) });
    let sessions: Vec<Arc<Session>> = status.iter().enumerate().map(one).collect();
    let figure = &mut |s: &Session, a: &str| Rc::new(Figure::create(FigureTheme::Robots, &format!("{}{a}", s.key())));
    let mut table = AccountTable::new(state, &sessions, figure, &HashSet::new());
    table.settle();
    table
}

fn draw_labels(table: &AccountTable, time: f64) {
    let scene = Scene { camera: Camera::new(0.0), time, now: time::now(), visible: Rect::new(-3000.0, -3000.0, 6000.0, 6000.0), strip: None };
    table.draw_labels(Surface::new().begin(10, 10, 1.0), &scene, None, None, None);
}

/// It was further down in the next picture at once.
#[test]
fn a_label_glides_when_its_room_changes() {
    let top = |t: &AccountTable| t.mission_tip(Camera::new(0.0), "a-0", time::now()).unwrap().y;
    let waiting = with(TableState::new("a"), &[SessionStatus::NeedsYou]);
    draw_labels(&waiting, 1.0);
    let before = top(&waiting);
    let idle = with(waiting.into_state(), &[SessionStatus::Idle]);
    let mut last = before;
    for i in 1..40 {
        draw_labels(&idle, 1.0 + i as f64 * 0.033);
        let y = top(&idle);
        assert!((0.0..=16.0).contains(&(y - last)), "from {last} to {y}");
        last = y;
    }
    assert!((last - before - 15.5).abs() < 0.01, "{before} {last}");
}

/// Where a table is bent, the label of a neighbour was over the hand.
#[test]
fn no_label_covers_a_raised_hand_at_a_bent_table() {
    let table = with(TableState::new("a"), &[SessionStatus::NeedsYou; 9]);
    draw_labels(&table, 1.0);
    let (camera, now) = (Camera::new(0.0), time::now());
    for seat in table.seats().iter().filter(|s| s.wing == 1) {
        let hand = camera.project(seat.position) + Point::new(58.0, -125.0);
        let hit = table.hit(camera, hand, now, true);
        assert!(hit.is_none_or(|s| s.key() == seat.session.key()), "{} is under a label", seat.session.key());
    }
}
