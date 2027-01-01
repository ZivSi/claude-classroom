// Shows the room that the WebAssembly program draws, and gives it the mouse and the news. All rules are in crates/web.
'use strict';

const $ = id => document.getElementById(id);
const canvas = $('room'), cardBox = $('card');
const screen2d = canvas.getContext('2d', { alpha: false });
const written = new TextEncoder(), read = new TextDecoder();

// What the program asks the browser for.

const FAMILY = ['Classroom, "Segoe UI", system-ui, sans-serif', '"Cascadia Mono", Consolas, ui-monospace, Menlo, "DejaVu Sans Mono", monospace'];
let paper = null;
function letters(font, size, width = 1, height = 1) {
  paper ||= document.createElement('canvas').getContext('2d', { willReadFrequently: true });
  // A new size also clears it.
  if (width > 1) { paper.canvas.width = width; paper.canvas.height = height; }
  paper.font = `${font & 1 ? 700 : 400} ${size}px ${FAMILY[font >> 1 & 1]}`;
  return paper;
}
const bytes = (at, length) => new Uint8Array(room.memory.buffer, at, length);
const text = (at, length) => read.decode(bytes(at, length));
const imports = { page: {
  now: () => Date.now(),
  ticks: () => performance.now(),
  local_offset: at => -new Date(at).getTimezoneOffset() * 60000 || 0,
  text_width: (at, length, font) => letters(font, 100).measureText(text(at, length)).width / 100,
  text_reach: (font, below) => {
    const m = letters(font, 100).measureText('x');
    return (below ? m.fontBoundingBoxDescent : m.fontBoundingBoxAscent) / 100;
  },
  text_paint: (at, length, font, size, x, y, width, height, pixels) => {
    const words = text(at, length), paper = letters(font, size, width, height);
    paper.fillText(words, x, y);
    bytes(pixels, width * height * 4).set(paper.getImageData(0, 0, width, height).data);
    paper.canvas.width = paper.canvas.height = 1;
  },
} };

let program = null; // Compiled once
let room = null; // The running program
let state = null; // The last news of the helper, as text
let isNew = false; // It was not shown yet
let connected = false;
let asleep = true; // Nobody sees the page, so it hears no news
let isBack = false; // Somebody sees it again
let ledAt; // When the last click on a note was
let trouble = 0;

/** Calls the program with a text. */
function tell(name, message, ...more) {
  const data = written.encode(message);
  bytes(room.space(data.length), data.length).set(data);
  return room[name](data.length, ...more);
}

/** For failures.txt beside the program, so that somebody can repair it. The helper leaves out what comes again. */
let told = 0;
function failed(problem, words = '') {
  if (told++ > 50) return;
  const body = [words, problem?.stack || problem, `Page of ${innerWidth} x ${innerHeight}, ${navigator.userAgent}`].filter(Boolean).join('\n').slice(0, 5000);
  fetch('failed', { method: 'POST', body }).catch(() => {});
}
addEventListener('error', e => failed(e.error || e.message));
addEventListener('unhandledrejection', e => failed(e.reason));

/** Nothing that goes wrong in the program may leave a dead page: it starts again, at first soon and then less often. */
function safely(run) {
  if (!room) return;
  try {
    run();
  } catch (problem) {
    console.error(problem);
    let words = '';
    try { words = text(room.failed_at(), room.failed()); } catch { /* It is too broken for that. */ }
    failed(problem, words);
    room = null;
    setTimeout(start, Math.min(60000, 1000 * 2 ** trouble++));
  }
}

async function start() {
  try {
    program ||= await WebAssembly.compileStreaming(fetch('room.wasm'));
    room = (await WebAssembly.instantiate(program, imports)).exports;
    // The room measures its words at once. Without this font they look different, and nothing else is wrong.
    await document.fonts.load('16px Classroom').catch(() => {});
    room.begin();
    if (hasLesson()) lesson.hidePopover(); // The new one knows nothing of the teacher there.
  } catch (problem) {
    console.error(problem);
    failed(problem);
    setTimeout(start, 3000);
    return;
  }
  isNew = state !== null;
  // A program that starts again knows nothing of the card that was open.
  if (card) showCard(null);
  size = '';
  fit();
}

// Drawing. No picture is made while nobody can see it, and none before it is due.

let size = '', image = null, timer = 0, frame = 0, drawnAt = 0, wall = '';
let box = null; // The canvas in real pixels: only the browser knows how it rounds, and one pixel off would blur everything
const canDraw = () => room && (connected || isOffline) && size !== '';

function fit() {
  const scale = devicePixelRatio || 1;
  const [width, height] = box || [0, 0];
  // A panel can open without any size and grow later.
  if (!width || !height) size = '';
  if (!room || !width || !height || size === `${width} ${height} ${scale}`) return;
  size = `${width} ${height} ${scale}`;
  safely(() => {
    [canvas.width, canvas.height] = [width, height];
    room.resize(width, height, scale);
    image = null;
    cover();
    // At once, or the page would flash. Before the first news there is nothing to show.
    if (state !== null) draw();
  });
}

/** For news and clicks: in the very next picture. A timer can be late, on a slow computer by a whole picture. */
function drawSoon() {
  clearTimeout(timer);
  timer = 0;
  ask();
}
/** Draws after so many milliseconds. */
function drawIn(ms) {
  clearTimeout(timer);
  timer = 0;
  if (frame) return;
  const wait = drawnAt + ms - performance.now() - 8;
  if (wait > 1) timer = setTimeout(() => { timer = 0; ask(); }, wait);
  else ask();
}

/**
 * A panel that is not shown says nothing about it, but gets no animation frames. T3 Code keeps the pages of all threads like that, and a
 * browser has only six connections to one address: a seventh page would stay white. So a page lets go of its connection when its frame does
 * not come, and begins without one.
 */
let doze = 0, canSleep = false;
function ask() {
  if (frame) return;
  doze ||= setTimeout(sleep, 4000);
  frame = requestAnimationFrame(() => {
    frame = 0;
    clearTimeout(doze);
    doze = 0;
    if (asleep) wakeUp();
    else if (canDraw()) safely(draw);
  });
}
function sleep() {
  asleep = canSleep = true;
  source?.close();
  [silence, quiet, asking].forEach(clearTimeout);
  silence = quiet = asking = 0;
}
/** The old picture stays until the first news. */
function wakeUp() {
  // Not after a reload, or two pages could reload each other for ever.
  if (canSleep || location.search) pages.postMessage('seen');
  asleep = false;
  isBack = true;
  // Meanwhile it can have been answered somewhere else.
  for (const mine of waits.values()) mine.mark = '';
  listenForLoss();
  connect();
}
/**
 * The browser forgets to stop the frames of a page that was hidden for the first time, until it is shown again or loaded again. So whoever is
 * seen now tells the others, and those who never slept load again. If they are seen too, that is all.
 */
const pages = new BroadcastChannel('classroom');
pages.onmessage = () => {
  // Whoever opens a chat first finishes that.
  isPassed = true;
  if (!going) rest();
};
let isPassed = false; // Another page is seen now
function rest() {
  // Without the helper, only an error of the browser would come, and it stays.
  const isLost = waited && !connected;
  if (!canSleep && !asleep && !isLost && !card?.naming && !isWriting()) location.reload();
}

let heededAt = 0;
function heed() {
  if (!isNew) return;
  heededAt = performance.now();
  isNew = false;
  if (isBack) room.skip_ahead();
  isBack = false;
  tell('set_state', state);
  // The person has clicked a note on the screen, so nothing may stand before the card of that Claude.
  const led = /"lookAt":\{[^{}]*"at":(-?\d+)/.exec(state)?.[1];
  if (led && led !== ledAt) document.querySelector('[popover]:popover-open')?.hidePopover();
  ledAt = led;
}
function draw() {
  heed();
  drawnAt = performance.now();
  canvas.style.visibility = 'visible';
  const next = room.draw();
  const memory = room.memory.buffer;
  // The memory can move when it grows.
  if (image?.data.buffer !== memory) {
    image = new ImageData(new Uint8ClampedArray(memory, room.pixels(), canvas.width * canvas.height * 4), canvas.width, canvas.height);
  }
  // While the window grows, the page behind the picture is seen for a moment. It gets the colour of the wall, which is another one at night.
  const now = new Uint8Array(memory, room.pixels(), 3).join();
  if (wall !== now) {
    document.documentElement.style.background = document.body.style.background = `rgb(${wall = now})`;
    document.body.style.setProperty('--floor', `rgb(${now})`); // For the note
  }
  const areas = new Uint32Array(memory, room.areas(), room.area_count() * 4);
  for (let i = 0; i < areas.length; i += 4) screen2d.putImageData(image, 0, 0, areas[i], areas[i + 1], areas[i + 2], areas[i + 3]);
  listen();
  drawIn(room.is_stale() ? 15 : next);
}

/** After every call: what the program has to say. */
function listen() {
  const length = room.take();
  if (!length) return;
  const news = JSON.parse(text(room.said(), length));
  if (news.header) showHeader(news.header);
  if ('card' in news) showCard(news.card);
  if (news.cheer) cheer();
  const acts = news.acts || [], opening = acts.find(act => act.act === 'open');
  // The second half of a double-click.
  const isAgain = opening && going?.key === opening.key && performance.now() - going.at < 1000;
  for (const act of acts) if (act !== opening && !(isAgain && act.act === 'uncover')) send(act);
  if (opening && !isAgain) openInT3(opening);
}

/** The teacher tells how much got done in the last day. The helper has measured it. */
async function cheer() {
  let name = 'I cannot count that right now. Try again later.';
  try {
    const answer = await fetch('cheer', { cache: 'no-store', signal: AbortSignal.timeout(5000) });
    if (answer.ok) name = await answer.text();
  } catch { /* It says so. */ }
  command({ do: 'cheer', name });
}

// The mouse. The program knows what it is on.

const CURSORS = ['', 'pointer', 'move', 'ew-resize'];
let button = -1, finger = 0; // The one that is down, and whose: a second finger does nothing
function mouse(run, then = () => drawIn(15)) {
  safely(() => {
    run();
    canvas.style.cursor = CURSORS[room.cursor()];
    listen();
    if (room.is_stale()) then();
  });
}
canvas.addEventListener('pointerdown', e => {
  if (button >= 0 || e.button === 1) return;
  [button, finger] = [e.button, e.pointerId];
  canvas.setPointerCapture(e.pointerId);
  document.activeElement?.blur();
  mouse(() => room.pressed(e.offsetX, e.offsetY, button === 2, e.ctrlKey), drawSoon);
});
canvas.addEventListener('pointermove', e => { if (button < 0 || e.pointerId === finger) mouse(() => room.moved(e.offsetX, e.offsetY)); });
canvas.addEventListener('pointerup', e => {
  if (button < 0 || e.pointerId !== finger) return;
  const right = button === 2;
  button = -1;
  mouse(() => room.released(e.offsetX, e.offsetY, right), drawSoon);
});
canvas.addEventListener('lostpointercapture', e => {
  if (e.pointerId !== finger) return;
  if (button >= 0) mouse(() => room.lost());
  button = -1;
});
canvas.addEventListener('pointerleave', () => { if (button < 0) mouse(() => room.left()); });
canvas.addEventListener('contextmenu', e => e.preventDefault());
canvas.addEventListener('wheel', e => {
  e.preventDefault();
  // A step of the wheel is 100 pixels, 3 lines or a page. Two fingers on a touchpad come as Ctrl with small steps.
  const step = e.deltaMode === 1 ? 3 : e.deltaMode === 2 ? 1 : e.ctrlKey ? 25 : 100;
  mouse(() => room.wheel(e.offsetX, e.offsetY, -e.deltaY / step));
}, { passive: false });

// The header and the card. Names and tasks come from outside: they only ever become text.

function make(tag, name, words) {
  const e = document.createElement(tag);
  if (name) e.className = name;
  if (words !== undefined) e.textContent = words;
  return e;
}
function command(message) {
  safely(() => {
    tell('command', JSON.stringify(message));
    listen();
    if (room.is_stale()) drawSoon();
  });
}
function control(words, message, name) {
  const b = make('button', name, words);
  b.type = 'button';
  b.onclick = () => command(message);
  return b;
}
$('whole').onclick = () => command({ do: 'wholeRoom' });
$('timeline').onclick = () => command({ do: 'showTimeline' });
$('themes').onclick = () => command({ do: 'showThemes' });
$('next').onclick = () => { if (header.next === 'go') command({ do: 'nextStep' }); };
$('suggestions').onclick = () => command({ do: 'suggestions', on: !header.suggestions });
$('monitoring').onclick = () => command({ do: 'monitoring', on: !header.monitoring });

let header = { empty: true }, isKnown = false, guided = false, hint = '', problem = '';
function showHeader(news) {
  if (news) [header, isKnown] = [news, true];
  document.body.classList.toggle('lesson', !!header.lesson);
  document.body.classList.toggle('dim', !!header.dim);
  if (document.body.classList.toggle('guided', !!header.monitoring) !== guided) {
    guided = !guided;
    cover();
  }
  $('whole').disabled = !header.moved;
  $('next').hidden = $('ideas').hidden = !header.monitoring;
  $('suggestions').setAttribute('aria-pressed', !!header.suggestions);
  $('examples').children[0].textContent = header.bare ? 'What does "Remove Claude" do?' : 'What does the sofa do?';
  $('next').classList.toggle('inviting', header.next === 'go');
  // Gray means off. Not `disabled`, which would take the keyboard away from it for good.
  $('next').setAttribute('aria-disabled', header.next !== 'go');
  $('next').title = header.next === 'go' ? 'To the next Claude who needs you' : 'It turns green when you are done with this Claude';
  $('waiting').hidden = !header.waiting;
  $('waiting').textContent = header.waiting || '';
  $('waiting').title = 'So many wait for you';
  $('monitoring').setAttribute('aria-pressed', !!header.monitoring);
  $('summary').textContent = header.summary || '';
  // Its words are in the picture, where a screen reader does not see them.
  canvas.setAttribute('aria-label', 'The room. The arrow keys go from one Claude to the next. ' + (header.advice ? 'Teacher: ' + header.advice : ''));
  const silent = waited && !connected;
  document.body.classList.toggle('gone', silent);
  document.body.classList.toggle('dark', !!header.dark);
  $('note').textContent = silent ? (header.empty ? '' : 'Not connected. It comes back by itself.') : hint || problem;
  $('empty').hidden = !header.empty || !(silent || connected && isKnown);
  $('empty').children[0].textContent = silent ? 'Not connected' : 'The classroom is empty';
  $('empty').children[1].textContent = silent ? 'The room comes back by itself.' : 'Start Claude Code, and it takes a seat here. For chats on another computer, open Settings and type its name or IP address.';
}

let card = null, waiting; // The card that has to wait until the mouse button is let go
let isPressing = false, isComposing = false;
let leftAt = 0; // So far the card was scrolled when the text of a file took its place
// Japanese, accents and the like are put together letter by letter, and a card made anew would break that off.
cardBox.addEventListener('compositionstart', () => { isComposing = true; });
cardBox.addEventListener('compositionend', () => { isComposing = false; setTimeout(showWaiting); });
cardBox.addEventListener('pointerdown', () => { isPressing = true; });
cardBox.addEventListener('keydown', e => { if (e.key === ' ' && e.target.tagName === 'BUTTON') isPressing = true; });
// The card may be gone since the button went down, and the click is not meant for the next one.
cardBox.addEventListener('click', e => { if (waiting !== undefined && id(waiting) !== id(card)) e.stopPropagation(); }, true);
// Dragging chosen text and scrolling with a finger end with a cancel, and nothing says so once another window has the keys.
for (const end of ['pointerup', 'pointercancel', 'keyup', 'blur']) addEventListener(end, () => {
  isPressing = false;
  // The click comes right after this.
  setTimeout(showWaiting);
});
function showWaiting() {
  if (waiting === undefined) return;
  const next = waiting;
  waiting = undefined;
  showCard(next);
}
addEventListener('keydown', e => {
  if (e.isComposing) return;
  // The browser closes what is open there.
  if (e.key === 'Escape') return document.querySelector(':popover-open') || command({ do: card ? 'close' : 'endLesson' });
  const way = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: 0, ArrowUp: 0 }[e.key];
  if (way === undefined || e.ctrlKey || e.altKey || e.metaKey || e.shiftKey || button >= 0) return;
  if (e.target.closest?.('textarea, input:not([type=checkbox]), [popover]')) return;
  e.preventDefault(); // Nothing scrolls.
  document.querySelector(':popover-open')?.hidePopover();
  command({ do: 'step', on: !!way });
  if (card?.kind === 'session') $('who').textContent = card.name + ', ' + card.status; // For screen readers
});

const id = c => c && c.kind + ' ' + (c.key || '') + ' ' + (c.leader || '') + ' ' + (c.path || '');
/** Finds the same button again on a card that was made anew. */
const nameOf = button => button.dataset.name || button.textContent;
function focusAgain(name) {
  if (name) [...cardBox.querySelectorAll('button, input')].find(b => nameOf(b) === name)?.focus({ preventScroll: true });
}
/** The words that somebody has chosen, to copy them, are chosen again on a card that was made anew. */
function cardTexts() {
  const all = [], walk = document.createTreeWalker(cardBox, NodeFilter.SHOW_TEXT);
  while (walk.nextNode()) all.push(walk.currentNode);
  return all;
}
function chosenWords() {
  const { anchorNode, anchorOffset, focusNode, focusOffset, isCollapsed } = getSelection();
  if (isCollapsed) return null;
  const all = cardTexts(), ends = [[anchorNode, anchorOffset], [focusNode, focusOffset]].map(([node, at]) => [all.indexOf(node), node.data, at]);
  return ends.every(([n]) => n >= 0) ? ends : null;
}
function chooseAgain(ends) {
  const all = cardTexts(), [from, to] = ends.map(([n, words]) => all[n]?.data === words ? all[n] : all.find(t => t.data === words));
  if (from && to) getSelection().setBaseAndExtent(from, ends[0][2], to, ends[1][2]);
}
function showCard(news) {
  if (isPressing || isComposing) {
    waiting = news;
    return;
  }
  waiting = undefined;
  // The same card stays scrolled where it was, and what was written stays too.
  const same = id(card) === id(news), isBack = card?.kind === 'doc' && news?.kind === 'session' && news.key === card.key;
  const top = same ? cardBox.scrollTop : isBack ? leftAt : 0;
  if (!same && news?.kind === 'doc') leftAt = cardBox.scrollTop;
  // What was said about another one is over.
  if (!same && news && hint && !going) say('');
  // Reading goes on while the session works.
  if (same && news?.kind === 'doc') {
    card = news;
    cardBox.querySelector('.status').replaceWith(statusLine(news));
    return load(news);
  }
  clearTimeout(counting);
  ticking = [];
  const old = same && card?.naming && news?.naming ? cardBox.querySelector('input') : null;
  const active = document.activeElement, focused = same && active !== old && cardBox.contains(active) ? nameOf(active) : '';
  const chosen = same && news ? chosenWords() : null;
  if (!same || !canChat(news)) chatting = '';
  listed &&= same || isBack || news?.changes;
  if (!same) forgetting = '';
  card = news;
  cardBox.hidden = !news;
  cardBox.className = (/^(session|doc|rules)$/.test(news?.kind) ? 'session' : '') + (chatting ? ' chat' : '');
  cardBox.replaceChildren(...(news ? { session: sessionCard, finished: finishedCard, doc: docCard, themes: themesCard, rules: rulesCard, timeline: timelineCard }[news.kind](news) : []));
  // The line for the answer is the same one as before.
  if (active !== cardBox && cardBox.contains(active)) active.focus({ preventScroll: true });
  const input = cardBox.querySelector('.naming input');
  if (input) {
    if (old) input.value = old.value;
    if (!old || active === old) input.focus({ preventScroll: true });
    // Whoever writes somewhere else on the card stays there.
    if (!old) input.select();
    else if (active === old) input.setSelectionRange(old.selectionStart, old.selectionEnd);
  }
  focusAgain(focused);
  if (chosen) chooseAgain(chosen);
  fitTexts();
  cardBox.scrollTop = top;
  if (!same) showAsks();
  tellViewed();
  if (chatting) drawChat(chatOf(chatting));
  showChatButton();
  cover();
}

/** Whose card is open is asked more often how its work stands. */
let viewed = '';
function tellViewed() {
  const key = card?.kind === 'session' && !card.leader ? card.key : '';
  if (key !== viewed) answerAsk({ act: 'viewed', key: viewed = key });
}

/** In a small window, what waits for an answer can be below the edge when a card opens. */
function showAsks() {
  const box = !chatting && cardBox.querySelector('.asks');
  if (box && !cardBox.scrollTop) cardBox.scrollTop = box.offsetTop + box.offsetHeight + 14 - cardBox.clientHeight;
}

/** Moves the room aside so that the card covers nothing, and the teacher below the buttons, which can take several rows. */
function cover() {
  const isNarrow = matchMedia('(max-width: 819px)').matches, box = isAsking() ? guide : cardBox;
  const covered = card || box === guide ? (isNarrow ? innerHeight - box.offsetTop + 12 : box.offsetWidth + (chatButton.hidden ? 48 : 108)) : 0;
  // The card begins right below the buttons.
  document.body.style.setProperty('--head', Math.max(84, $('tools').getBoundingClientRect().bottom + 10) + 'px');
  // Beside the card, or right above it.
  chatButton.style.setProperty('--at', (isNarrow ? cardBox.offsetTop - 56 : cardBox.offsetTop + Math.min(150, cardBox.offsetHeight / 2 - 26)) + 'px');
  document.body.style.setProperty('--note', (isNarrow && covered || 16) + 'px');
  safely(() => {
    room.covered(isNarrow ? 0 : covered, isNarrow ? covered : 0, $('tools').parentNode.getBoundingClientRect().bottom + 6);
    if (room.is_stale()) drawIn(15);
  });
}

function title(words) {
  const line = make('div', 'title');
  const name = make('h3', '', words);
  name.title = words;
  line.append(name, control('Close', { do: 'close' }));
  return line;
}

// The person has opened the list of changed files on this card.
let listed = false;
// T3 Code can take seconds, so the button itself says that the click has counted.
const OPEN = 'Open in T3 Code', OPENING = 'Opening…';
/** How it is: a dot and a word. And how long ago the last news came, if that can be old. */
function statusLine(c) {
  const words = c.status, status = make('p', words === 'PR for you' ? 'status gold' : 'status'), dot = make('i', 'dot');
  if (c.urgent || words === 'Working' && !c.heard) dot.classList.add('beats');
  // News make the card anew, and the pulse goes on where it was.
  dot.style.setProperty('--begun', -(Date.now() % 1600) + 'ms');
  status.style.setProperty('--own', c.color);
  status.append(dot, make('b', '', words));
  if (c.state) status.append(make('span', 'state ' + c.state, c.state));
  if (c.heard) status.append(make('span', '', c.heard));
  return status;
}

function sessionCard(c) {
  const key = c.key, all = [], head = make('div', 'head'), top = title(c.name);
  if (c.hasLink) {
    const open = control(going?.key === key ? OPENING : OPEN, { do: 'open', key }, c.urgent ? 'open urgent' : 'open');
    open.dataset.name = 'open';
    top.lastChild.before(open);
  }
  head.append(top);
  all.push(head);
  if (c.naming) {
    const form = make('form', 'naming'), input = make('input'), line = make('div', 'line');
    input.value = c.name;
    input.maxLength = 40;
    input.placeholder = 'Write a name…';
    input.setAttribute('aria-label', 'Name');
    form.onsubmit = e => {
      e.preventDefault();
      command({ do: 'rename', key, name: input.value });
    };
    line.append(make('button', 'main', 'Save name'));
    if (c.named) line.append(control('Use its own name', { do: 'rename', key, name: '' }));
    form.append(input, line);
    head.append(form);
  }
  head.append(statusLine(c));
  if (c.leader) head.append(make('p', 'agent', 'Agent of ' + c.leader));
  const part = ([name, value]) => {
    const row = make('div', name === 'Error' ? 'part failed' : 'part');
    row.append(make('h4', '', name), make('p', 'text', value));
    return row;
  };
  const errors = c.rows.filter(([name]) => name === 'Error').map(part);
  if (chatting) return [head, ...errors, ...chatParts(c)];
  if (c.task) {
    const task = make('div', 'part task-part');
    task.append(make('h4', '', 'Task'), make('p', 'text', c.task.name || c.task.words));
    if (c.task.name && c.task.words) task.append(make('small', 'text', c.task.words));
    all.push(task);
  }
  if (c.busyWith || c.doing) {
    const row = part(['Current sub task', c.busyWith || c.doing]);
    if (c.busyWith && c.doing) row.append(make('small', 'text', c.doing));
    all.push(row);
  }
  if (c.blocked) all.push(part(['Blocked by', c.blocked]));
  all.push(...errors);
  if (c.asks) all.push(lit(asksBox(key, c.asks, c.wants, c)));
  else if (c.reply !== null) {
    const box = make('div', 'asks');
    if (c.reply) box.append(make('small', '', SENT));
    else box.append(...aboutParts(key, c.about, c), make('h4', '', 'Claude asks'), make('p', 'question', c.question), ...answered(c.answers, replyBox(key, c.insight?.tip || '', c.answers.length ? OTHER : undefined)));
    all.push(lit(box));
  } else if (c.your) all.push(yourBox(c.your, key, c.hasLink));
  // That it waits for the person stands above already.
  if (c.done || c.dod) all.push(doneBox(key, c, c.verdict));
  if (c.insight && !(c.verdict && !c.insight.tip) && !((c.asks || c.reply === false) && !c.insight.say && !c.insight.tip)) all.push(howBox(key, c.insight, c.hasLink));
  if (c.boosts) all.push(boostBox(key, c.boosts));
  if (c.said) {
    const said = make('div', 'said');
    said.append(make('h4', '', 'Claude wrote'), make('p', 'text', c.said));
    all.push(said);
  }
  if (c.way || c.pull) all.push(wayBox(key, c.way || { steps: [] }, c.pull, c.hasLink));
  if (c.jobs.length) all.push(jobsBox(c.jobs));
  if (c.works) {
    const works = make('div', 'works');
    works.append(make('h4', '', 'Why Claude thinks he is done'), make('p', 'text', c.works));
    all.push(works);
  }
  all.push(...c.rows.filter(([name]) => name !== 'Error').map(part));
  if (c.docs.length) {
    const docs = make('div', 'part docs');
    docs.append(make('h4', '', c.docsTitle));
    for (const { path, name, about } of c.docs) {
      const doc = control(undefined, { do: 'doc', path }, 'doc');
      doc.append(make('b', '', name), make('small', '', about));
      docs.append(doc);
    }
    all.push(docs);
  }
  if (c.changed) {
    const box = make('div', 'part docs'), b = control(`Changed files (${c.changed[0]})`, 0, 'unfold');
    b.dataset.name = 'files';
    b.setAttribute('aria-expanded', listed);
    b.onclick = () => {
      listed = !listed;
      // With the news that came while the button was down.
      showCard(waiting ?? card);
    };
    box.append(b);
    if (listed) {
      for (const [path, times] of c.changed[1]) {
        const at = Math.max(path.lastIndexOf('/'), path.lastIndexOf('\\')) + 1, name = path.slice(at), kind = name.split('.').pop().slice(0, 4);
        const row = control(undefined, { do: 'changes', path }, 'file'), sign = make('i', '', kind), words = make('div');
        // Each kind of file has a colour of its own.
        sign.style.setProperty('--hue', [...kind].reduce((sum, c) => sum * 7 + c.charCodeAt(), 0) % 360);
        words.append(make('b', '', name), make('small', '', path.slice(0, at ? at - 1 : 0)));
        row.append(sign, words, times > 1 ? make('small', '', times + ' edits') : '');
        box.append(row);
      }
      if (c.changed[2]) box.append(make('small', '', c.changed[2]));
    }
    all.push(box);
  }
  if (c.facts.length) {
    const facts = make('dl', 'part');
    for (const [name, value] of c.facts) facts.append(make('dt', '', name), make('dd', 'text', value));
    all.push(facts);
  }
  if (c.tokens) all.push(tokenBox(c.tokens));
  const line = make('div', 'part line foot');
  if (c.more !== null) {
    const more = control(c.more ? 'Less' : 'More', { do: 'more' }, 'unfold');
    more.dataset.name = 'more';
    more.setAttribute('aria-expanded', c.more);
    line.append(more);
  }
  if (c.canReturn) line.append(control('Return to Desk', { do: 'return', key }));
  if (c.leave) line.append(control(c.leave, { do: c.toSofa ? 'dismiss' : 'remove', key }));
  if (c.leader) line.append(control('Show ' + c.leader, { do: 'select', key }));
  all.push(line);
  return all;
}

/**
 * The small chat with one Claude, in place of the rest of its card. Claude's messages have two lines at most, and a click shows all of one. The
 * helper reads them from T3 Code, and only while the chat is open. What somebody writes here stays while the card is made anew.
 */
let chatting = ''; // Whose chat is open
let heardAside = ''; // The last side answer that was seen
const chats = new Map();
const asides = new Map(); // After which message somebody asked by the way
const chatButton = $('chat');
const asideMark = c => c.aside && !c.aside.busy ? c.key + c.aside.question + c.aside.answer : '';
function chatOf(key) {
  let mine = chats.get(key);
  if (mine) return mine;
  for (const [other, { input, isBusy }] of chats) if (!input.value && !isBusy) chats.delete(other);
  const list = make('div', 'msgs'), form = make('form', 'write'), input = make('textarea'), send = make('button', 'main send'), side = make('button', 'side', 'By the way'), words = make('small');
  const newId = () => `${Date.now()} ${Math.random()}`;
  chats.set(key, mine = { key, list, form, input, all: null, sent: null, open: new Set(), problem: '', shown: '', top: 0, isLow: true, loadedAt: 0, isBusy: false });
  let id = newId();
  [list.tabIndex, input.rows, input.maxLength, send.title, side.type] = [0, 1, 2000, 'Send', 'button'];
  list.setAttribute('role', 'log');
  list.setAttribute('aria-label', 'Chat');
  list.onscroll = () => { [mine.top, mine.isLow] = [list.scrollTop, list.scrollHeight - list.scrollTop - list.clientHeight < 30]; };
  send.setAttribute('aria-label', 'Send');
  words.setAttribute('role', 'status');
  mine.hint = () => {
    const isPlan = waits.get(key)?.box.dataset.kind === 'plan';
    input.placeholder = isAside() ? 'Ask a quick question…' : isPlan ? 'Or write what to change…' : mine.c?.reply === false && mine.c.answers.length ? OTHER : 'Write to Claude…';
    input.setAttribute('aria-label', input.placeholder);
  };
  const show = isAside => {
    side.setAttribute('aria-pressed', isAside);
    mine.hint();
    words.textContent = isAside ? 'Its work goes on. The answer comes here.' : '';
    words.className = '';
  };
  const isAside = () => side.getAttribute('aria-pressed') === 'true';
  show(false);
  side.title = 'Ask something while it goes on with its work';
  side.onclick = () => { show(!isAside()); input.focus(); };
  input.oninput = e => {
    if (!e.isComposing) clean(input);
    // What went wrong was about the words before.
    if (words.className) show(isAside());
  };
  input.onkeydown = e => {
    if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) {
      e.preventDefault();
      form.requestSubmit();
    } else blurOnEscape(e);
  };
  form.onsubmit = async e => {
    e.preventDefault();
    const text = input.value.trim(), aside = isAside();
    if (!text || mine.isBusy) return;
    mine.isBusy = input.readOnly = true;
    // It stands there at once, until T3 Code tells it as well.
    if (!aside) mine.sent = { words: plainLine(text), times: timesOf(mine, text), at: Date.now() };
    mine.isLow = true;
    drawChat(mine);
    const problem = await sendTo(key, text, id, aside ? 'ask' : 'say', aside ? {} : { brief: true });
    mine.isBusy = input.readOnly = false;
    tellIfGone(form, problem);
    show(aside && !!problem);
    if (problem) {
      mine.sent = null;
      [words.textContent, words.className] = [problem, 'wrong'];
    } else {
      [input.value, form.draft] = [form.draft || '', ''];
      id = newId();
      if (!aside) command({ do: 'answered', key, tip: mine.c.insight?.tip || '' });
    }
    drawChat(mine);
    loadChat(mine, true);
  };
  const line = make('div', 'line');
  line.append(side, words);
  form.append(input, send, line);
  return mine;
}
const plainLine = text => text.replace(/\s+/g, ' ').trim();
const timesOf = (mine, text) => (mine.all || []).filter(m => m.who === 'you' && m.words.slice(0, 150) === plainLine(text).slice(0, 150)).length;
function loadChat(mine, isUrgent) {
  const isSeen = () => chatting === mine.key && card?.key === mine.key && !asleep;
  clearTimeout(mine.timer);
  const rest = isUrgent ? 0 : mine.loadedAt + 1500 - Date.now();
  if (rest > 0 || mine.isLoading) {
    mine.timer = setTimeout(() => { if (isSeen()) loadChat(mine); }, Math.max(rest, 300));
    return;
  }
  mine.isLoading = true;
  (async () => {
    try {
      const answer = await fetch('chat?key=' + encodeURIComponent(mine.key), { cache: 'no-store', signal: AbortSignal.timeout(45000) });
      if (answer.status === 200) [mine.all, mine.problem] = [await answer.json(), ''];
      else mine.problem = 'The messages cannot be read right now.';
    } catch { mine.problem = 'The classroom does not answer.'; }
    [mine.isLoading, mine.loadedAt] = [false, Date.now()];
    if (mine.sent && !mine.isBusy && (timesOf(mine, mine.sent.words) > mine.sent.times || Date.now() - mine.sent.at > 60000)) mine.sent = null;
    if (chatting === mine.key) drawChat(mine);
    // News of the card come at once. This is for what the card does not tell.
    mine.timer = setTimeout(() => { if (isSeen()) loadChat(mine); }, mine.sent ? 1500 : mine.all?.some(m => m.unseen) ? 3000 : 8000);
  })();
}
/** `m.whole`: there is more than its two lines. */
function bubble(mine, m, name = '') {
  const isOpen = m.whole && mine.open.has(m.id), box = make(m.whole ? 'button' : 'p', `msg ${m.who} ${name}` + (isOpen ? ' whole-msg read' : ''));
  if (isOpen) box.append(...paragraphs(m.whole));
  else box.append(make('span', 'two', m.words));
  if (m.unseen) box.append(make('small', '', 'Claude did not see it yet...'));
  box.again = () => bubble(mine, { ...m, id: m.id || 'sent', whole: m.words }, name);
  if (m.whole) {
    [box.type, box.title, box.dataset.name] = ['button', isOpen ? 'Show less' : 'Show all of it', 'msg ' + m.id];
    box.setAttribute('aria-expanded', !!isOpen);
    box.onclick = () => {
      if (!getSelection().isCollapsed) return;
      if (!mine.open.delete(m.id)) mine.open.add(m.id);
      [mine.isLow, mine.top] = [false, mine.list.scrollTop];
      drawChat(mine);
    };
  }
  return box;
}
function drawChat(mine) {
  const { c, list, all } = mine, asks = c.reply === false ? c.question : '';
  const isWorking = c.status === 'Working';
  const now = JSON.stringify([all, mine.sent, mine.problem, [...mine.open], c.aside, asks, isWorking && c.doing]);
  if (now !== mine.shown) {
    mine.shown = now;
    // What Claude has not seen yet comes after the last thing that was said.
    const said = all?.findLast(m => !m.unseen);
    const parts = (all || []).flatMap(m => {
      const isLast = m === said;
      // The question that waits stands right above the line for the answer.
      if (isLast && asks && plainLine(asks).startsWith(m.words.replace(/…$/, ''))) return [];
      return [m.id, bubble(mine, m.asks && !(isLast && asks) ? { ...m, words: m.asks, whole: m.whole || m.words } : m)];
    });
    if (mine.sent && timesOf(mine, mine.sent.words) <= mine.sent.times) parts.push(bubble(mine, { who: 'you', words: mine.sent.words, unseen: true }, 'late'));
    const last = said?.id;
    // A side question stays where it was asked.
    if (c.aside && all && asides.get(c.key)?.question !== c.aside.question) asides.set(c.key, { question: c.aside.question, after: last });
    const after = c.aside ? parts.indexOf(asides.get(c.key)?.after) : -1, later = after < 0 || asides.get(c.key).after === last ? [] : parts.splice(after + 2);
    if (c.aside) {
      if (c.aside.question) parts.push(bubble(mine, { who: 'you', words: c.aside.question }, 'btw'));
      const answer = c.aside.answer || 'The answer is in its side chat in T3 Code.';
      parts.push(c.aside.busy ? thinking('btw', 'Answering') : bubble(mine, { who: 'claude', id: 'aside', words: plainLine(answer), whole: answer.length > 96 && answer }, 'btw'));
    }
    parts.push(...later);
    if (isWorking) parts.push(thinking('', c.doing || 'Working'));
    if (mine.problem) parts.push(make('small', '', mine.problem));
    else if (!parts.length && !asks) parts.push(make('small', '', all ? 'No messages yet.' : 'One moment…'));
    list.replaceChildren(...parts.filter(part => part instanceof Node));
    // Some have few letters, and still more than two lines.
    for (const box of list.querySelectorAll('p.msg')) if (box.firstChild.scrollHeight > box.firstChild.clientHeight + 2) box.replaceWith(box.again());
  }
  placeChat(mine);
}
const placeChat = mine => {
  mine.hint();
  mine.list.scrollTop = mine.isLow ? mine.list.scrollHeight : mine.top;
};
function chatParts(c) {
  const mine = chatOf(c.key), dock = make('div', c.reply === false ? 'asks dock' : 'dock');
  mine.c = c;
  heardAside = asideMark(c) || heardAside;
  if (c.reply === false) dock.append(make('h4', '', 'Claude asks'), make('p', 'question', c.question), ...answered(c.answers, mine.form));
  else dock.append(mine.form);
  loadChat(mine);
  return [mine.list, ...c.asks ? [lit(asksBox(c.key, c.asks, c.wants, c))] : [], lit(dock)];
}
/** Only whoever has a chat in T3 Code can be written to. */
const canChat = c => c?.kind === 'session' && c.hasLink && !c.leader && !c.naming;
function showChatButton() {
  chatButton.hidden = !canChat(card);
  chatButton.setAttribute('aria-pressed', !!chatting);
  chatButton.title = chatting ? 'Back to its card' : 'Chat with this Claude';
  chatButton.setAttribute('aria-label', chatButton.title);
  chatButton.classList.toggle('news', !!card && !chatting && !!card.aside && !!asideMark(card) && asideMark(card) !== heardAside);
}
chatButton.onclick = () => {
  if (!canChat(card)) return;
  chatting = chatting ? '' : card.key;
  if (chatting) chatOf(chatting).isLow = true;
  cardBox.scrollTop = 0;
  showCard(card);
  if (chatting) chatOf(chatting).input.focus({ preventScroll: true });
};

/** All tokens until now: the sum, a bar with its parts, and what each part is. */
function tokenBox({ new: fresh, parts, again }) {
  const box = make('div', 'tokens'), top = make('div', 'line'), bar = make('div', 'bar'), list = make('dl');
  top.append(make('h4', '', 'New tokens'), make('b', '', fresh));
  for (const [at, { name, count, share }] of parts.entries()) {
    const piece = make('i');
    piece.style.flexGrow = share;
    if (share) bar.append(piece);
    piece.className = ['wrote', 'read'][at];
    const title = make('dt', piece.className, name);
    list.append(title, make('dd', '', count));
  }
  box.append(top, bar, list);
  if (again) box.append(make('small', '', `Not counted: ${again} of old chat. It goes along again at every step, and costs much less.`));
  return box;
}

/** How it goes: a few words, one short line, the latest steps as marks, and what Claude asks for. */
let hinted = { about: '', id: '', said: '' }; // The message of the teacher that is shown, and what became of it
/** `idea`: what is open, if it is only a tip. Then nothing is wrong. */
function hintBox(key, text, hasLink, stop, idea, rule) {
  const about = key + text, box = make('div', rule ? 'your' : 'hint'), line = make('div', 'line'), said = make('small');
  if (hinted.about !== about) hinted = { about, id: `${Date.now()} ${Math.random()}`, said: '' };
  const send = make('button', 'main', hasLink ? stop ? 'Stop it and send' : 'Send to Claude' : 'Copy for Claude'), fine = rule ? control('Not now', { do: 'notNow', key }) : control('No need', { do: 'fine', key });
  if (!rule) fine.title = idea ? 'You do not want this tip.' : 'The teacher is wrong. It leaves this Claude alone for a while.';
  if (stop && hasLink) send.title = 'Stops the command that hangs, then sends the message.';
  said.setAttribute('role', 'status');
  said.textContent = hinted.said;
  send.dataset.name = 'hint';
  send.onclick = async () => {
    if (send.getAttribute('aria-disabled')) return;
    send.setAttribute('aria-disabled', true);
    const problem = hasLink ? await sendTo(key, text, hinted.id, 'say', { stop }) : await copy(text);
    send.removeAttribute('aria-disabled');
    if (hinted.about === about) hinted.said = problem || (hasLink ? 'Sent to Claude' : 'Copied. Paste it into its chat.');
    said.textContent = hinted.said;
    tellIfGone(box, problem);
    if (!problem) command({ do: 'answered', key, tip: card?.insight?.tip || '' });
  };
  line.append(send, fine);
  box.append(make('h4', '', rule ? 'You would ask' : idea ? 'Tip from the teacher' : 'What the teacher would write'), ...idea ? [make('b', '', idea)] : [], make('p', 'text', text), ...rule ? [make('small', 'text', rule)] : [], line, said);
  return box;
}

const offered = new Set(); // The rules that were shown already
let offeredAt = 0; // When the last one came or was answered
/** A question to a Claude by a rule of the person, or a rule that was noticed: that one has an id. */
function yourBox({ id, words, because }, key, hasLink) {
  if (!id) return hintBox(key, words, hasLink, false, '', 'From your way: ' + because);
  const box = make('div', 'your'), line = make('div', 'line');
  line.append(control('Remember', { do: 'keep', key: id }, 'main'), control('Only this time', { do: 'drop', key: id }));
  for (const b of line.children) b.dataset.name = b.textContent + id;
  if (!offered.has(id)) offeredAt = performance.now();
  offered.add(id);
  // Nobody can have read it that fast: the click was meant for what stood there before.
  line.addEventListener('click', e => {
    const isBlind = e.detail > 1 || performance.now() - offeredAt < 600;
    if (isBlind) e.stopPropagation();
    else offeredAt = performance.now();
  }, true);
  box.append(make('h4', '', 'Remember this?'), make('p', 'text', words), make('small', 'text', because), line);
  return box;
}

/** "Your way": what the person has decided, and a line to write a rule. */
const unfolded = new Set(); // The lists that the person has opened there
let forgetting = ''; // The rule whose "Forget" was clicked once
let adding; // The same line for as long as the page is open
function rulesCard(c) {
  if (!adding) {
    const input = make('input'), said = make('small', 'wrong');
    adding = make('form', 'link');
    [input.placeholder, input.ariaLabel, input.maxLength, input.autocomplete] = ['Add a rule', 'Add a rule', 200, 'off'];
    input.onkeydown = blurOnEscape;
    said.setAttribute('role', 'status');
    adding.onsubmit = async e => {
      e.preventDefault();
      clean(input);
      if (input.readOnly || !input.value.trim()) return;
      input.readOnly = true;
      said.textContent = await sendTo('', input.value, '', 'rule');
      input.readOnly = false;
      if (!said.textContent) input.value = '';
    };
    adding.append(input, make('button', '', 'Add'), said);
  }
  const head = make('div', 'head'), write = make('div'), says = make('small', '', c.says), look = make('div', 'ways'), many = c.projects.length > 1;
  says.setAttribute('role', 'status');
  head.append(title('Your way'), make('small', '', 'What you decided. The classroom asks your Claudes about it.'));
  for (const [key, name] of c.projects) look.append(control(many ? name : 'Look in CLAUDE.md', { do: 'gather', key }));
  write.append(adding, ...many ? [make('small', 'from', 'Look in the CLAUDE.md of')] : [], look, says);
  const rowOf = ({ id, words, because }) => {
    const row = make('div', 'rule'), isSure = forgetting === id, b = control(isSure ? 'Forget?' : 'Forget', 0, isSure ? 'sure' : '');
    b.dataset.name = 'forget' + id;
    b.ariaLabel = b.textContent + ' ' + words;
    b.onclick = e => {
      // A double click is no answer.
      if (e.detail > 1) return;
      if (isSure) return command({ do: 'forget', key: id });
      forgetting = id;
      showCard(waiting ?? card);
    };
    row.append(make('b', 'text', words), make('small', 'text', because), b);
    return row;
  };
  const backOf = ({ id, words, because }) => {
    const row = make('div', 'rule'), b = control('Bring back', 0);
    b.dataset.name = 'back' + id;
    b.ariaLabel = 'Bring back ' + words;
    // The second half of a double click would hit the next one.
    b.onclick = e => e.detail > 1 || command({ do: 'back', key: id });
    row.append(make('b', 'text', words), make('small', 'text', because), b);
    return row;
  };
  // Closed at first: the card is about the rules.
  const fold = (name, about, lines, rowOf) => {
    const box = make('div', 'never'), isOpen = unfolded.has(name), b = control(`${isOpen ? 'Hide' : 'Show'} ${name}`, 0);
    b.dataset.name = name;
    b.ariaExpanded = isOpen;
    b.onclick = () => {
      if (!unfolded.delete(name)) unfolded.add(name);
      showCard(waiting ?? card);
    };
    box.append(...lines.length ? [b] : [], make('small', '', about));
    return [box, ...isOpen ? lines.map(rowOf) : []];
  };
  const all = c.all.map(rowOf);
  if (!all.length && !c.offers.length) all.push(make('p', 'none', 'No rules yet. Write one, or just go on working.'));
  const agenda = fold('your agenda', c.agenda.length ? 'What you are after. It grows with what you write, and gets shorter every two hours.' : 'Your agenda is still empty. It comes from what you write to your Claudes.', c.agenda, rowOf);
  const never = c.never.length ? fold('forgotten rules', 'Nothing like them is offered again.', c.never, backOf) : [];
  return [head, ...c.offers.map(o => yourBox(o)), write, ...all, ...agenda, ...never];
}

/** The light around what waits for the person goes on where it was, also on a card that is made anew. */
function lit(box) {
  box.style.setProperty('--late', -(performance.now() % 2400) + 'ms');
  return box;
}

/** A small round sign, the same everywhere, that says in three words what it means, and below which step it was. A `title` of the browser would come late. */
function signOf(kind, words, step) {
  const sign = make('i', 'sign ' + kind);
  sign.setAttribute('role', 'img');
  sign.dataset.tip = step ? `${words}\n${step}` : words;
  sign.setAttribute('aria-label', step ? `${words}: ${step}` : words);
  return sign;
}

/** Whether the definition of done was met, and then what had to be true and what the work shows. */
function doneBox(key, { done, unchecked, hasLink, dod }, verdict) {
  const box = make('div', 'dod'), top = make('h4', '', done ? 'Was DoD met?' : 'DoD'), list = make('ul');
  top.title = 'DoD: definition of done';
  top.append(make('b', { Yes: 'met', No: 'missing' }[done] || '', done));
  box.append(top);
  if (dod) box.append(make('p', 'text', dod));
  if (unchecked) box.append(make('small', '', 'Switch on "Teacher checks" in Settings to know it.'));
  if (!verdict) return box;
  const { points, say } = verdict, names = { met: 'This is done', missing: 'Not done yet', open: 'Not proven yet' };
  top.append(make('small', '', `${points.filter(p => p.proof === 'met').length} of ${points.length}`));
  for (const { words, proof, seen } of points) {
    const row = make('li', proof), sign = signOf({ met: 'good', missing: 'wrong', open: 'open' }[proof], names[proof]);
    row.append(sign, make('b', 'text', words), make('small', 'text', seen));
    list.append(row);
  }
  box.append(list);
  if (say) box.append(hintBox(key, say, hasLink));
  return box;
}

function howBox(key, how, hasLink) {
  const box = make('div', 'how ' + how.sign), marks = make('span', 'marks');
  box.setAttribute('aria-label', 'How it goes');
  marks.setAttribute('role', 'group');
  marks.setAttribute('aria-label', `Last ${how.steps.length} steps: ${how.steps.filter(wrong => wrong).length} went wrong`);
  how.steps.forEach((wrong, i) => marks.append(wrong ? signOf('wrong', wrong, how.did?.[i]) : make('i')));
  if (how.head) box.append(make('h3', '', how.head), make('p', '', how.hint), marks);
  if (how.say) box.append(hintBox(key, how.say, hasLink, how.stop, how.idea));
  if (how.tip) {
    const tip = make('p', 'tip');
    tip.append(make('b', '', 'TIP from Claude'), how.tip);
    if (!how.answer || how.answered) box.append(tip);
    if (how.answer && how.answered) {
      const line = make('div', 'reply');
      line.append(make('small', '', 'Sent to Claude'));
      box.append(line);
    } else if (how.answer) {
      const asks = make('div', 'asks');
      asks.append(tip, replyBox(key, how.tip));
      box.append(lit(asks));
    }
  }
  return box;
}

/**
 * One line to answer the tip. It stays the same while the card is made anew, with everything written in it, also when Claude asks for something
 * else meanwhile or the person looks at another card.
 */
const replies = new Map();
/** As `is_unseen` in crates/core/src/text.rs. Text that somebody copied can hide whole sentences, and Claude would read them. */
const UNSEEN = /[\u00AD\u034F\u115F\u1160\u200B\u2028-\u202E\u2060-\u206F\u3164\uFE00-\uFE0D\uFEFF\uFFA0\uFFF9-\uFFFB\u{1D173}-\u{1D17A}\u{E0000}-\u{E0FFF}]/gu;
const isWriting = () => thinks || lesson.matches(':popover-open') || isAsking() && $('question').value
  || cardBox.contains(adding) && adding.querySelector('input').value
  || cardBox.contains(linking) && linking.querySelector('input').value
  || [...boosting.values()].some(({ busy }) => busy)
  || [...chats.values()].some(({ input, isBusy }) => isBusy || input.value && cardBox.contains(input))
  || [...replies.values()].some(({ input }) => input.value && cardBox.contains(input))
  || [...waits.values()].some(({ box, inputs, isBusy }) => cardBox.contains(box) && (isBusy || inputs.some(input => input.value)));
function clean(input) {
  const seen = input.value.replace(UNSEEN, '');
  if (seen === input.value) return;
  const at = input.value.slice(0, input.selectionStart).replace(UNSEEN, '').length;
  input.value = seen;
  input.setSelectionRange(at, at);
}
function blurOnEscape(e) {
  if (e.key !== 'Escape') return;
  e.stopPropagation(); // Only the choice of letters, or only the writing ends
  if (!e.isComposing) e.target.blur();
}
const OTHER = 'Or something else…';
/** Two answers of Claude above the line `form`: a click sends one like something typed there. The line is for any other answer. */
function answered(answers, form) {
  const input = form.querySelector('input, textarea');
  if (!answers.length) return [form];
  const chips = make('div', 'ways');
  for (const words of answers) {
    const chip = make('button', '', words);
    [chip.type, chip.dataset.name] = ['button', 'answer ' + words];
    chip.onclick = () => {
      if (input.readOnly) return;
      form.querySelector('.side[aria-pressed=true]')?.click();
      // What stands in the line is no part of it, and comes back.
      form.draft = input.value;
      input.value = words;
      form.requestSubmit();
    };
    chips.append(chip);
  }
  return [chips, form];
}
function replyBox(key, tip, hint = 'Answer Claude…') {
  const old = replies.get(key);
  if (old) {
    if (old.tip !== tip) old.words.hidden = true;
    [old.tip, old.input.placeholder] = [tip, hint];
    old.input.setAttribute('aria-label', hint);
    return old.box;
  }
  // Only what somebody has written is worth keeping.
  for (const [other, { input }] of replies) if (!input.value || replies.size > 50) replies.delete(other);
  const box = make('form', 'reply'), input = make('input'), button = make('button', 'main'), words = make('small');
  const mine = { tip, box, input, words };
  // T3 Code takes the same one only once, however often it is sent.
  const newId = () => `${Date.now()} ${Math.random()}`;
  let id = newId();
  replies.set(key, mine);
  input.maxLength = 2000;
  input.placeholder = hint;
  input.setAttribute('aria-label', input.placeholder);
  button.setAttribute('aria-label', 'Send');
  button.title = 'Send';
  words.setAttribute('role', 'status');
  words.hidden = true;
  // At once, so that what is sent is what is seen.
  input.oninput = e => { if (!e.isComposing) clean(input); };
  input.onkeydown = blurOnEscape;
  box.onsubmit = async e => {
    e.preventDefault();
    if (!input.value.trim() || button.disabled) return;
    button.disabled = input.readOnly = true;
    const tip = mine.tip;
    const problem = await sendTo(key, input.value, id);
    tellIfGone(box, problem);
    button.disabled = input.readOnly = false;
    words.hidden = false;
    words.textContent = problem || 'Sent to Claude';
    words.className = problem ? 'wrong' : '';
    if (!problem) {
      [input.value, box.draft] = [box.draft || '', ''];
      id = newId();
      // Claude can have asked for something else since then.
      if (mine.tip === tip && !input.value) replies.delete(key);
      command({ do: 'answered', key, tip });
    }
  };
  box.append(input, button, words);
  return box;
}

/**
 * What Claude waits for in T3 Code: may it do this, or questions with choices. The helper knows it, and is asked only while the card is open.
 * The box of one request stays the same while the card is made anew, with everything that is picked or written.
 */
const SENT = 'Sent to Claude';
const waits = new Map(); // By the key of the session
const TRY_AGAIN = [500, 1000, 2000, 4000, 8000]; // T3 Code can know of it a moment later than Claude Code
function asksBox(key, mark, wants, c) {
  let mine = waits.get(key);
  if (!mine) {
    for (const [other, { isBusy }] of waits) if (!isBusy && waits.size > 20) waits.delete(other);
    waits.set(key, mine = { box: make('div', 'asks'), id: '', mark: '', number: 0, tries: 0, shownAt: 0, isBusy: false, problem: '', inputs: [] });
  }
  Object.assign(mine, { wants, c });
  // It was answered or asked meanwhile, or the card was closed and is open again.
  if (mine.mark !== mark || !cardBox.contains(mine.box)) {
    Object.assign(mine, { mark, tries: 0 });
    if (!mine.id) mine.box.replaceChildren(...wants ? [make('p', '', wants)] : [], make('small', '', 'One moment…'));
    loadAsks(key, mine);
  }
  return mine.box;
}
async function loadAsks(key, mine) {
  const number = ++mine.number;
  clearTimeout(mine.timer);
  let news = null, words = '';
  try {
    const answer = await fetch('asks?key=' + encodeURIComponent(key), { cache: 'no-store', signal: AbortSignal.timeout(45000) });
    if (answer.status === 200) news = await answer.json();
    else if (answer.status === 503) words = await answer.text();
  } catch { words = 'The classroom does not answer.'; }
  if (number !== mine.number || mine.isBusy) return;
  const isLast = !news && mine.tries >= TRY_AGAIN.length;
  if (news) mine.tries = 0;
  else if (!isLast) mine.timer = setTimeout(() => { if (cardBox.contains(mine.box) && !asleep) loadAsks(key, mine); }, TRY_AGAIN[mine.tries++]);
  // The same request stays as it is, with all that is written in it. And who does not answer has not said that it is over.
  if (news && news.id === mine.id || words && mine.id) return;
  if (!news && !words && !mine.id && !isLast) return;
  // Its box goes, and what went wrong is still told.
  if (mine.id && mine.problem) say(mine.problem);
  Object.assign(mine, { id: news?.id || '', inputs: [], problem: '' });
  mine.shownAt = performance.now();
  const isNew = !mine.box.querySelector('button');
  mine.box.replaceChildren(...(news ? askParts(key, mine, news) : [make('p', '', mine.wants), make('small', '', words)]));
  if (isNew && news && cardBox.contains(mine.box)) showAsks();
  fitTexts();
  cover();
}
/** What a question is about: what Claude wrote before it, or else the step that it is at. Nothing is made up. */
let lastAbout = {};
function aboutParts(key, words, c) {
  words ||= c.way?.steps.find(step => step.state === 'now')?.words;
  if (!words) return [];
  if (lastAbout.key !== key || lastAbout.words !== words) {
    const text = make('div', 'whole read about'), more = make('small', 'about', 'Scroll in it to see all of it.');
    text.append(...paragraphs(words));
    text.tabIndex = 0;
    text.onscroll = () => { text.dataset.top = text.scrollTop; };
    more.hidden = true;
    lastAbout = { key, words, parts: [make('h4', 'about', 'What this is about'), text, more] };
  }
  return lastAbout.parts;
}
/** Long texts scroll inside of their box. It says so, and keeps its place on a card that is made anew. */
function fitTexts() {
  for (const text of cardBox.querySelectorAll('.whole')) {
    text.scrollTop = text.dataset.top || 0;
    text.nextSibling.hidden = text.scrollHeight <= text.clientHeight + 2;
  }
}
const PARTS = { command: '', file_path: 'File', old_string: 'Old text', new_string: 'New text', content: 'Text', replace_all: 'Everywhere' };
function askParts(key, mine, news) {
  const said = make('small'), line = make('div', 'line'), all = [];
  mine.box.dataset.kind = news.kind;
  said.setAttribute('role', 'status');
  /** Sends it once, however often somebody clicks. What was written stays until T3 Code has it. */
  const send = async (button, more) => {
    // The box can just have come under the mouse, and that click was meant for what stood there before.
    if (mine.isBusy || mine.id !== news.id || performance.now() - mine.shownAt < 600 || button.classList.contains('waits')) return;
    mine.isBusy = true;
    said.className = said.textContent = '';
    const buttons = line.querySelectorAll('button');
    for (const b of buttons) b.setAttribute('aria-disabled', true);
    const words = button.textContent;
    button.textContent = 'Sending…';
    const problem = await answerAsk({ act: 'respond', ...more, key, request: news.id });
    mine.isBusy = false;
    tellIfGone(mine.box, problem);
    button.textContent = words;
    for (const b of buttons) b.removeAttribute('aria-disabled');
    mine.problem = problem;
    if (problem) {
      said.className = 'wrong';
      said.textContent = problem;
    } else {
      Object.assign(mine, { id: '', inputs: [] });
      mine.box.dataset.kind = '';
      mine.box.replaceChildren(make('small', '', SENT));
    }
    // The next one, or whether this one still waits.
    mine.tries = 0;
    if (problem || news.others) loadAsks(key, mine);
    cover();
  };
  const button = (words, name, more) => {
    const b = make('button', name, words);
    b.type = 'button';
    // So that the keyboard never stands on the button of another request.
    b.dataset.name = words + ' ' + news.id;
    b.onclick = e => { if (e.detail < 2) send(b, more()); };
    return b;
  };
  if (news.kind !== 'plan') all.push(...aboutParts(key, news.before, mine.c));
  if (news.kind === 'may') {
    all.push(make('h4', '', news.isWhole ? 'Allow this?' : 'Answer in T3 Code'));
    if (news.about) all.push(make('b', 'about-tool', news.about));
    if (news.why) all.push(make('p', '', news.why));
    for (const [name, words] of news.parts) {
      // What Claude says about it is no part of what it would do.
      if (name === 'description') {
        all.push(make('p', '', words));
        continue;
      }
      // What changes in a file has a sign before each line. It comes from room.css, so the text stays as it is. The name of a part is a class only
      // here: a server can call its parts as it likes, and a class could hide or colour them.
      const isChange = /^(Edit|MultiEdit|Write)$/.test(news.about) && /^(old_string|new_string|content)$/.test(name);
      const text = make('pre', isChange ? 'whole ' + name : 'whole', isChange ? '' : words), more = make('small', '', 'Scroll in it to see all of it.');
      // With an empty line after a last line break, or nobody would see it. And no line at all if there is no text.
      if (isChange && words) text.append(...words.split('\n').map((line, i, all) => make('div', '', i < all.length - 1 ? line + '\n' : line)));
      text.tabIndex = 0;
      text.onscroll = () => { text.dataset.top = text.scrollTop; };
      more.hidden = true;
      if (PARTS[name] !== '') all.push(make('small', '', PARTS[name] || name));
      all.push(text, more);
    }
    if (news.isWhole) line.append(button('Allow', 'main', () => ({ allow: true })), button('Deny', '', () => ({ allow: false })));
    if (news.canAuto) {
      const auto = button('Auto mode', 'far', () => ({ act: 'auto' }));
      auto.title = 'From now on, Claude decides on routine steps itself. It can still ask about others.';
      line.append(auto);
    }
    if (!news.isWhole) all.push(make('p', '', 'Not all of it is known here, so look at it there first.'));
  } else if (news.kind === 'plan') {
    const plan = make('div', 'whole plan read'), more = make('small', '', 'Scroll in it to see all of it.');
    plan.append(...paragraphs(news.plan));
    plan.tabIndex = 0;
    plan.onscroll = () => { plan.dataset.top = plan.scrollTop; };
    more.hidden = true;
    all.push(make('h4', '', 'Is this plan good?'), plan, more);
    line.append(button('Yes, do it', 'main', () => ({ allow: true })));
    all.push(line, replyBox(key, '', 'Or write what to change…'));
    line.dataset.isIn = true;
  } else if (news.kind === 'questions') {
    const replies = news.questions.map(() => ({ picked: [], own: '' }));
    news.questions.forEach((question, i) => all.push(...askQuestion(question, replies[i], mine, () => {
      const isReady = news.questions.every((q, n) => !q.must || replies[n].picked.length || replies[n].own.trim());
      go.classList.toggle('waits', !isReady);
    })));
    const go = button('Send to Claude', 'main waits', () => ({ answers: replies }));
    line.append(go);
  } else all.push(make('p', '', 'Only T3 Code can take the answer to this one. Open it there.'));
  if (news.others) all.push(make('small', '', news.others === 1 ? '1 more waits after this one.' : `${news.others} more wait after this one.`));
  if (line.firstChild && !line.dataset.isIn) all.push(line);
  all.push(said);
  return all;
}
/** One question: its choices as chips, and a line for own words. As in T3 Code, one takes the place of the other. */
function askQuestion(question, reply, mine, changed) {
  const chips = make('div', 'ways'), about = make('small'), input = make('input');
  const show = () => {
    [...chips.children].forEach((chip, i) => chip.setAttribute('aria-pressed', reply.picked.includes(i)));
    about.textContent = reply.picked.map(i => question.options[i].about).filter(Boolean).join('\n') || (question.many ? 'You can pick several.' : '');
    about.hidden = !about.textContent;
    changed();
  };
  question.options.forEach((option, i) => {
    const chip = make('button', '', option.label);
    chip.type = 'button';
    chip.title = option.about;
    chip.dataset.name = `chip ${question.words} ${i}`;
    chip.onclick = () => {
      if (mine.isBusy) return;
      const isPicked = reply.picked.includes(i), others = question.many ? reply.picked.filter(n => n !== i) : [];
      reply.picked = isPicked ? others : [...others, i].sort((a, b) => a - b);
      reply.own = input.value = '';
      show();
    };
    chips.append(chip);
  });
  input.maxLength = 2000;
  input.placeholder = question.options.length ? 'Or in your own words…' : 'Your answer…';
  input.setAttribute('aria-label', 'Your own words: ' + question.words);
  input.dataset.name = 'own ' + question.words;
  input.oninput = e => {
    if (!e.isComposing) clean(input);
    reply.own = input.value;
    if (reply.own.trim()) reply.picked = [];
    show();
  };
  input.onkeydown = blurOnEscape;
  if (question.own) mine.inputs.push(input);
  // Without it, `changed` would come before there is a button.
  queueMicrotask(show);
  const all = [make('h4', '', question.title || 'Claude asks'), make('p', 'question', question.words)];
  if (question.options.length) all.push(chips, about);
  if (question.own) all.push(input);
  return all;
}
/** What went wrong, or empty. */
async function answerAsk(act) {
  try {
    const answer = await fetch('do', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(act) });
    return answer.ok ? await answer.text() : 'This did not work. Try again.';
  } catch {
    return 'The classroom does not answer. Click once more: it cannot count twice.';
  }
}

/** What goes out with a click, and what is chosen after a click on one: the same rules as `Boosts::chosen` and `turned` in `core/src/boost.rs`. */
function chosen(boosts, picked) {
  const some = boosts.all.filter(b => picked?.includes(b.id));
  return some.length || picked && !picked.length ? some : boosts.all.filter(b => b.id === boosts.first);
}
function turned(boosts, picked, id) {
  const now = chosen(boosts, picked).map(b => b.id);
  return now.includes(id) ? now.filter(i => i !== id) : [...now, id];
}

/** Messages that make this Claude work better, with the one that fits picked. Several can be picked, and go out as one. Nothing goes out without a
    click. They are folded until one of them fits, unless the person has opened or closed them since then. */
/** A small rocket on its way up: flame, fins, body and window, each with a colour of its own. */
const ROCKET = [['#F59E0B', 'M8.2 14.2C5.6 14.8 4.6 17 4.4 19.6 7 19.4 9.2 18.4 9.8 15.8Z'],
  ['#DC2626', 'M9.2 9.2 5.4 9.6 3 13.2 7.6 13.4ZM14.8 14.8 14.4 18.6 10.8 21 10.6 16.4Z'],
  ['#2563EB', 'M21 3C15 2.8 10.6 5.6 7.4 12.6L11.4 16.6C18.4 13.4 21.2 9 21 3Z'], ['#FFF', 'M15.2 6.7A2.1 2.1 0 1 0 15.21 6.7Z']];
function rocket() {
  return drawing('rocket', '0 0 24 24', ROCKET.map(([fill, d]) => ({ fill, d })));
}
/** A picture of paths. */
function drawing(name, viewBox, paths) {
  const draw = (tag, more) => {
    const e = document.createElementNS('http://www.w3.org/2000/svg', tag);
    for (const name in more) e.setAttribute(name, more[name]);
    return e;
  };
  const picture = draw('svg', { viewBox, class: name, 'aria-hidden': true });
  picture.append(...paths.map(path => draw('path', path)));
  return picture;
}
const boosting = new Map(); // What is chosen, sent or went wrong, by the key of the session
function boostBox(key, boosts) {
  if (!boosting.has(key)) {
    // What is on its way, or did not arrive, is still told when the person comes back.
    for (const [other, { busy, wrong }] of boosting) if (!busy && !wrong) boosting.delete(other);
    boosting.set(key, { fold: null, picked: null, said: '', wrong: false, busy: false, mark: `${Date.now()} ${Math.random()}` });
  }
  const mine = boosting.get(key), box = make('div', 'boost');
  // The card can have been made anew since then.
  Object.assign(mine, { box, boosts });
  const set = news => {
    Object.assign(mine, news);
    if (!mine.box.isConnected) return;
    const active = document.activeElement, focused = mine.box.contains(active) ? nameOf(active) : '';
    mine.box.replaceWith(boostBox(key, mine.boosts));
    focusAgain(focused);
    cover();
  };
  const picked = chosen(boosts, mine.picked), text = picked.map(b => b.text).join(boosts.between);
  const line = make('div', 'line'), top = make('div', 'top');
  top.append(rocket(), make('h4', '', 'Boost this Claude'));
  box.append(top);
  if (boosts.sent) {
    Object.assign(mine, { picked: null, said: '' });
    box.append(make('small', '', 'Sent to Claude'));
    return box;
  }
  // The first click can bring another button under the mouse. The second one of a double-click is not meant for that.
  const button = (name, words, click) => {
    const b = make('button', name, words);
    b.type = 'button';
    b.onclick = e => { if (e.detail < 2) click(); };
    return b;
  };
  // What the person has begun there never folds away under the mouse.
  const fits = boosts.fits > 0, isFolded = mine.fold?.fits === fits ? mine.fold.on : !(fits || mine.picked || mine.busy || mine.said);
  // No action, so it looks like none, and it stands beside the title: there it never moves.
  const fold = button('unfold', isFolded ? (boosts.fits ? `${boosts.fits} fit${boosts.fits > 1 ? '' : 's'} now` : 'Show more') : 'Show less', () => set({ fold: { fits, on: !isFolded } }));
  fold.dataset.name = 'ways';
  fold.setAttribute('aria-expanded', !isFolded);
  top.append(fold);
  if (!isFolded) {
    const [name, why] = !picked.length ? ['Pick a boost', 'Claude gets what you pick as one message.']
      : picked.length > 1 ? [`${picked.length} together`, 'Claude gets all of them in one message.'] : [picked[0].name, picked[0].why];
    box.append(make('b', '', name), make('p', 'about', why));
  }
  if (!isFolded) {
    const some = picked.length > 1 ? picked.length + ' ' : '';
    const send = button('main', boosts.canSend ? `Send ${some}to Claude` : `Copy ${some}for Claude`, async () => {
      if (mine.busy || !picked.length) return;
      set({ busy: true, said: '', wrong: false });
      const problem = boosts.canSend ? await sendTo(key, text, mine.mark + picked.map(b => b.id)) : await copy(text);
      tellIfGone(mine.box, problem);
      if (!problem && boosts.canSend) {
        Object.assign(mine, { mark: `${Date.now()} ${Math.random()}`, picked: null });
        command({ do: 'answered', key });
      }
      set({ busy: false, said: problem || (boosts.canSend ? '' : 'Copied. Paste it into its chat.'), wrong: !!problem });
    });
    send.title = text;
    send.dataset.name = 'send';
    // Not `disabled`, which would take the keyboard away from it.
    send.setAttribute('aria-disabled', mine.busy || !picked.length);
    line.append(send);
  }
  // Those that fit light up, and stand before the others. A change of the choice moves none of them.
  const lit = make('div', 'ways lit'), list = make('div', 'ways');
  for (const [i, b] of boosts.all.entries()) {
    // With the news of this moment, and not of when it was drawn.
    const pick = button('', b.name, () => { if (!mine.busy) set({ picked: turned(mine.boosts, mine.picked, b.id), said: '', wrong: false }); });
    pick.title = b.why;
    pick.setAttribute('aria-pressed', picked.includes(b));
    (i < boosts.fits ? lit : list).append(pick);
  }
  if (line.firstChild) box.append(line);
  if (boosts.fits && !isFolded) box.append(make('p', 'fits', boosts.fits > 1 ? 'These fit now' : 'This fits now'), lit, make('p', 'fits others', 'More'));
  if (!isFolded) box.append(list);
  // Below the buttons, so that none of them moves.
  if (mine.said) {
    const said = make('small', mine.wrong ? 'wrong' : '', mine.said);
    said.setAttribute('role', 'status');
    box.append(said);
  }
  return box;
}

/** Whoever has gone on to another Claude also hears that something did not arrive. */
function tellIfGone(box, problem) {
  if (problem && !cardBox.contains(box)) say('Your message did not arrive. ' + problem);
}

/** Puts words into the chat of a session. The answer is what went wrong, or empty. T3 Code takes the same `id` only once. */
async function sendTo(key, text, id, act = 'say', more = {}) {
  try {
    const body = JSON.stringify({ act, key, text, id, ...more });
    const answer = await fetch('do', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body });
    return answer.ok ? await answer.text() : 'This did not work. Try again.';
  } catch {
    return 'The classroom does not answer. Try again.';
  }
}

async function copy(text) {
  try {
    await navigator.clipboard.writeText(text);
    return '';
  } catch {
    return 'It cannot be copied here. It says: ' + text;
  }
}

const SIGNS = { done: 'Done', now: 'Now', next: 'Next', background: 'Still running in the background', guess: 'A guess' };
let asked = { key: '', steps: new Set(), folds: new Set() }; // What the person has opened on this card
function wayBox(key, way, pull, hasChat) {
  if (asked.key !== key) asked = { key, steps: new Set(), folds: new Set() };
  const box = make('div', 'way'), list = make('ol'), lines = [], running = [], times = {};
  if (!way.steps.length) {
    if (!pull) return make('p', 'none', 'No steps yet.');
    list.append(pullLine(key, pull, hasChat));
    box.append(list);
    return box;
  }
  box.append(make('h4', '', way.own ? "Claude's plan" : 'What Claude did'));
  if (!way.own) box.append(make('p', 'quiet', 'It has not written a list.'));
  way.steps.forEach(step => {
    // The same words can come again.
    const nth = times[step.words] = (times[step.words] || 0) + 1;
    lines.push(stepLine(step, step.words + ' ' + nth, way.runs, running));
  });
  const [from, until] = way.view;
  const earlier = lines.slice(0, from), later = lines.slice(until);
  if (earlier.length) list.append(foldLine('earlier', earlier), ...earlier);
  list.append(...lines.slice(from, until));
  if (later.length) list.append(foldLine('later', later), ...later);
  if (pull) list.append(pullLine(key, pull, hasChat));
  box.append(list);
  if (running.length) tick(running);
  return box;
}

/** Whoever comes back from their browser has looked at the pull request, and "Next step" can invite again. */
let looksAt = '', isAway = false;
function whenBack(key) {
  [looksAt, isAway] = [key, false];
}
addEventListener('blur', () => { isAway = true; });
for (const back of ['focus', 'pointerdown', 'keydown']) addEventListener(back, () => {
  if (!looksAt || !isAway) return;
  const key = looksAt;
  looksAt = '';
  command({ do: 'reviewed', key });
}, true);
const reviewing = new Map(); // The session whose pull request is on its way to the browser, or did not get there
/** The last step is for the person: a click shows the pull request in their browser. Without its address, it leads to the chat that has it. */
function pullLine(key, pull, hasChat) {
  const line = make('li', 'step pull'), button = make('button'), name = make('b'), about = make('small');
  const said = make('div', 'why'), problem = make('p', 'wrong text'), take = make('button', '', 'Copy address');
  [button.type, button.dataset.name, take.type, take.dataset.name] = ['button', 'pull', 'button', 'copy pull'];
  said.setAttribute('role', 'status');
  const words = make('span'), stroke = { fill: 'none', 'stroke-width': 2.4, 'stroke-linecap': 'round', 'stroke-linejoin': 'round' };
  words.append(name, about);
  // A branch that comes back, and an arrow
  button.append(drawing('branch', '0 0 24 24', [{ ...stroke, d: 'M8.5 4.5 6 19.5M7.6 11 17.5 9l1.3 9' },
    { d: 'M8.5 1.2a3.4 3.4 0 1 0 .01 0ZM6 16.2a3.4 3.4 0 1 0 .01 0ZM18.8 15a3.4 3.4 0 1 0 .01 0ZM17.5 6.8a2.2 2.2 0 1 0 .01 0Z' }]),
  words, drawing('go', '0 0 24 24', [{ ...stroke, d: 'm10 7 5 5-5 5' }]));
  const show = () => {
    const { busy, wrong } = reviewing.get(key) || {};
    name.textContent = busy ? 'Opening…' : pull.name ? 'Review PR ' + pull.name : 'Review the PR';
    about.textContent = pull.link || (hasChat ? 'Its address is in the chat.' : 'Its address is not known.');
    // Not `disabled`, which would take the keyboard away from it.
    button.setAttribute('aria-disabled', !!busy || !pull.link && !hasChat);
    problem.textContent = wrong || '';
    said.replaceChildren(...wrong ? [problem, take] : []);
  };
  button.onclick = async () => {
    if (reviewing.get(key)?.busy) return;
    if (!pull.link) return hasChat && command({ do: 'open', key });
    const set = news => {
      reviewing.set(key, news);
      // The card can have been made anew since then.
      if (reviewing.shown?.key === key) reviewing.shown.show();
      cover();
    };
    set({ busy: true });
    whenBack(key);
    const wrong = await sendTo(key, '', '', 'review');
    if (wrong) looksAt = '';
    if (wrong && (reviewing.shown?.key !== key || !cardBox.contains(reviewing.shown.line))) say('The pull request did not open. ' + wrong);
    if (wrong) return set({ wrong });
    // The browser needs a moment. An impatient click would open it again.
    setTimeout(() => set({}), 2000);
  };
  take.onclick = async () => {
    const failed = await copy(pull.link);
    if (failed) problem.textContent = failed;
    else take.textContent = 'Copied';
  };
  reviewing.shown = { key, show, line };
  show();
  line.append(make('i', 'node'), button, said);
  return line;
}

/** One line for the steps above or below those in view. A click shows them, and another one folds them again. */
function foldLine(which, steps) {
  const line = make('li', 'step fold ' + which), button = make('button', 'unfold');
  const show = () => {
    const isOpen = asked.folds.has(which);
    button.textContent = `${isOpen ? 'Hide ' : ''}${steps.length} ${which} steps`;
    button.setAttribute('aria-expanded', isOpen);
    for (const one of steps) one.hidden = !isOpen;
  };
  button.type = 'button';
  button.dataset.name = 'fold ' + which;
  button.onclick = () => {
    if (!asked.folds.delete(which)) asked.folds.add(which);
    show();
    cover();
  };
  show();
  line.append(button);
  return line;
}

/** One step: a sign, its words, its time, what came out of it, and why behind the question mark. */
function stepLine(step, name, runs, running) {
  const line = make('li', 'step ' + step.state), sign = make('i', 'node'), time = make('span', 'time');
  const ask = make('button', 'ask', '?'), why = make('p', 'why');
  const isNow = step.state === 'now';
  sign.setAttribute('role', 'img');
  sign.setAttribute('aria-label', isNow && !runs ? 'Stopped here' : SIGNS[step.state]);
  const show = () => {
    const took = step.since === null ? step.took : Math.max(0, Date.now() - step.since), words = took === null ? '' : spent(took);
    let long = 'Not started yet.';
    if (step.state === 'done') long = words ? `Took ${words}.` : 'Nobody saw how long it took.';
    else if (step.state === 'background') long = `It still runs in the background${words ? `, for ${words}` : ''}.`;
    else if (isNow) long = !words ? '' : runs ? `${words} so far.` : `${words} until it stopped.`;
    time.textContent = step.state === 'guess' ? 'maybe' : words;
    why.textContent = `${step.why} ${long}`;
  };
  show();
  if (step.since !== null) running.push(show);
  [ask.type, ask.dataset.name, ask.title] = ['button', 'why ' + name, 'Why?'];
  ask.setAttribute('aria-label', 'Why: ' + step.words);
  const open = () => {
    why.hidden = !asked.steps.has(name);
    ask.setAttribute('aria-expanded', !why.hidden);
  };
  ask.onclick = () => {
    if (!asked.steps.delete(name)) asked.steps.add(name);
    open();
    cover();
  };
  open();
  line.append(sign, make('b', '', step.words), time, ask, ...step.found ? [make('p', 'found', step.found)] : [], why);
  return line;
}
/** What runs in the background, and for how long. */
function jobsBox(jobs) {
  const box = make('div', 'way jobs'), list = make('ol'), running = [];
  for (const job of jobs) {
    const line = make('li', 'step background'), sign = make('i', 'node'), time = make('span', 'time');
    const show = () => { time.textContent = spent(Math.max(0, Date.now() - job.since)); };
    show();
    running.push(show);
    line.append(sign, make('b', '', job.words), time);
    list.append(line);
  }
  box.append(make('h4', '', jobs.length > 1 ? 'Running commands' : 'Running command'), list);
  tick(running);
  return box;
}
/** All times of this card that go on. */
let ticking = [];
function tick(running) {
  ticking.push(...running);
  clearTimeout(counting);
  counting = setTimeout(() => {
    if (!asleep) for (const show of ticking) show();
    tick([]);
  }, 1000);
}
/** "12 s", "3 min", "1 h 5 min". */
function spent(ms) {
  const seconds = Math.floor(ms / 1000), minutes = Math.floor(seconds / 60), hours = Math.floor(minutes / 60);
  if (minutes < 1) return seconds + ' s';
  if (hours < 1) return minutes + ' min';
  return `${hours} h` + (minutes % 60 ? ` ${minutes % 60} min` : '');
}

function docCard(c) {
  const box = make('div', 'text read');
  setTimeout(() => { if (!box.firstChild) box.textContent = 'One moment…'; }, 400);
  reading = { box, n: undefined, loadedAt: Infinity };
  load(c);
  const head = make('div', 'head'), top = title(c.name);
  top.lastChild.before(control('Back', { do: 'closeDoc' }, 'open'));
  head.append(top, statusLine(c));
  return [head, box];
}

/** Gets the text of a file by its place among those that the session has read. If the place changes about now, it may have been that of another one. */
let reading = null;
async function load(c) {
  const mine = reading;
  // What is changed goes on while somebody looks, but not under the mouse of whoever marks words in it.
  if (c.n === mine.n || performance.now() - mine.loadedAt > 3000 && !(c.changes && c.n && getSelection().isCollapsed)) return;
  mine.n = c.n;
  let words = 'This file is not on the list any more.', parts;
  if (c.n !== null) {
    try {
      const of = encodeURIComponent, answer = await fetch(c.changes ? `changes?key=${of(c.key)}&file=${of(c.path)}` : `doc?key=${of(c.key)}&n=${c.n}`, { cache: 'no-store', signal: AbortSignal.timeout(10000) });
      words = answer.ok || c.changes && answer.status === 503 ? await answer.text() : 'This file cannot be read here.';
      if (answer.ok && c.changes) parts = changed(words);
    } catch {
      words = 'This file cannot be read now. Go back and try again.';
    }
  }
  // Another card, or another place since then.
  if (reading !== mine || mine.n !== c.n) return;
  mine.loadedAt = performance.now();
  mine.box.replaceChildren(...(parts || paragraphs(words)));
  cover();
}

/** What git says about a file: each line with its sign, and a line above each place. */
function changed(words) {
  const box = make('div', 'whole diff');
  for (const line of words.replace(/\n$/, '').split('\n')) {
    const kind = { '-': 'del', '+': 'ins', '@': 'hunk' }[line[0]] || '';
    box.append(make('div', kind, kind === 'hunk' ? line.replace(/^@@ (-.*? @@ ?)?/, '') || '…' : line));
  }
  return [make('small', '', 'All that is not committed yet, also from you or another Claude.'), box];
}

/** A Markdown file as a small page: headings, lists, code and quotes. Only ever text, never a link or HTML. As in `core/markdown.rs`. */
function paragraphs(words) {
  const all = [];
  // The last part, which the next line can go on with, and the signs that end a part with code
  let last, fence;
  const add = (tag, look, text) => all.push(last = Object.assign(make(tag, look), { words: text }));
  const goOn = (tag, look, text) => {
    const fits = last && (last.className === look || !look && /^(LI|BLOCKQUOTE)$/.test(last.tagName));
    if (fits) last.words += (look === 'code' ? '\n' : ' ') + text; else add(tag, look, text);
  };
  for (const line of words.split(/\r?\n/)) {
    const text = line.trim();
    let m;
    if (fence) {
      if (text.startsWith(fence) && !text.replaceAll(fence[0], '')) fence = last = undefined; else goOn('pre', 'code', line);
    } else if (all.length > 4000) goOn('p', 'code', line);
    else if (m = /^(`{3,}|~{3,})[^`]*$/.exec(text)) [fence, last] = [m[1]];
    else if (!text || /^([-*_])\1\1+$/.test(text)) last = undefined;
    else if (m = /^(#{1,6}) +(.*?)[ #]*$/.exec(text)) {
      add('h4', `h${m[1].length}`, m[2]);
      last = undefined;
    } else if (text[0] === '|') {
      if (!/[^|:\- ]/.test(text)) continue;
      if (last?.tagName !== 'TABLE') add('table', '', '');
      const row = make('tr');
      for (const words of text.replace(/^\||\|$/g, '').split('|')) {
        const cell = make('td');
        cell.append(...inline(words.trim()));
        row.append(cell);
      }
      last.append(row);
    } else if (text[0] === '>') goOn('blockquote', 'quote', text.slice(1).trim());
    else if (m = /^([-*+]|\d{1,3}[.)]) +(\[[ xX]\] )?(.*)$/.exec(text)) {
      add('li', 'item', m[3]);
      last.dataset.mark = m[2] ? '☐☑'[+(m[2] !== '[ ] ')] : m[1].length > 1 ? m[1] : '•';
      last.style.marginLeft = `${20 + 14 * Math.min(4, line.search(/\S/) >> 1)}px`;
    } else goOn('p', '', text);
  }
  for (const part of all) {
    if (part.className === 'code') part.textContent = part.words;
    else part.append(...inline(part.words));
  }
  return all;
}

/** Bold words and code within a line, and only the words of a link. */
function inline(words) {
  return words.split(/(`[^`]+`|\*\*.+?\*\*|(?<!\w)\*[^\s*][^*]*\*(?!\w))/).map((piece, i) => {
    if (i % 2 && piece[0] === '`') return make('code', '', piece.slice(1, -1));
    const text = piece.replace(/\[([^[\]]*)\]\([^)]*\)/g, '$1');
    if (i % 2) return text[1] === '*' ? make('b', '', text.slice(2, -2)) : make('i', '', text.slice(1, -1));
    return text;
  });
}

function finishedCard(c) {
  const tasks = make('div', 'tasks'), take = control('Copy');
  take.onclick = async () => take.textContent = await copy(today) ? 'Not copied' : 'Copied';
  let day, today = '';
  for (const t of c.all) {
    const b = control(undefined, { do: 'select', key: t.key }, 'task');
    b.append(make('small', '', t.when), make('b', '', t.name), make('span', '', t.task));
    if (t.result) b.append(make('small', 'two', t.result));
    if (t.day) tasks.append(make('h4', '', day = t.day));
    if (t.day === 'Today') tasks.lastChild.append(take);
    // One line each, for a standup or a journal
    if (day === 'Today') today += `${t.name}${t.task && ': ' + t.task}${t.result && ' - ' + t.result}`.replace(/\s+/g, ' ') + '\n';
    tasks.append(b);
  }
  return [title('Finished'), tasks, control('Clear the sofa', { do: 'clearSofa' })];
}

/**
 * The "?" at the end of the buttons: questions about the program itself. The helper has a new Claude answer them from docs/GUIDE.md, and nothing goes
 * out without a click. This card is no part of the program's, so no news can take away what somebody writes there.
 */
const guide = $('guide');
const isAsking = () => guide.matches(':popover-open');
let talk = [], thinks = false; // The last questions, each with its answer (`a`) or what went wrong (`wrong`)
function keepTalk() {
  // For when the page loads itself again.
  try { sessionStorage.guide = JSON.stringify([talk, $('question').value]); } catch { /* Then not. */ }
}
function showTalk() {
  const answers = $('answers');
  let last;
  answers.replaceChildren(...talk.flatMap(({ q, a, wrong }) => {
    const box = make('div', wrong ? 'wrong read' : 'read');
    if (a) box.append(...paragraphs(a));
    else if (wrong) box.textContent = wrong;
    else {
      const line = make('p', 'thinking', 'Thinking');
      line.append(make('i'), make('i'), make('i'));
      box.append(line);
    }
    return [last = make('b', '', q), box];
  }));
  if (last) answers.scrollTop = last.offsetTop;
  $('asking').querySelector('button').setAttribute('aria-disabled', thinks);
  cover();
}
$('asking').onsubmit = async e => {
  e.preventDefault();
  const words = $('question'), q = words.value.replace(UNSEEN, '').trim();
  if (!q || thinks) return;
  const last = talk.filter(one => one.a).slice(-3), one = { q };
  // The helper needs no more of them, and refuses what is too long, or half a character at the end.
  const before = last.map(({ q, a }) => ({ q, a: a.slice(0, 4000).replace(/[\uD800-\uDBFF]$/, '') }));
  talk = [...last, one];
  words.value = '';
  thinks = true;
  showTalk();
  keepTalk();
  try {
    const body = JSON.stringify({ question: q, before });
    const answer = await fetch('ask', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body, signal: AbortSignal.timeout(120000) });
    const said = await answer.text();
    one[answer.ok ? 'a' : 'wrong'] = said || 'This did not work. Try again.';
  } catch {
    one.wrong = 'The classroom does not answer. Try again.';
  }
  thinks = false;
  // It can be sent again as it was.
  if (one.wrong) words.value ||= q;
  showTalk();
  keepTalk();
};
// With the keyboard, a click up there takes nothing away, and the card that it opens would stay hidden behind this one.
$('tools').addEventListener('click', e => { if (isAsking() && !$('help').contains(e.target)) guide.hidePopover(); }, true);
$('question').oninput = keepTalk;
$('question').onkeydown = e => {
  if (e.key !== 'Enter' || e.shiftKey || e.isComposing) return;
  e.preventDefault();
  $('asking').requestSubmit();
};
for (const b of $('examples').children) b.onclick = () => {
  $('question').value = b.textContent;
  $('question').focus();
  keepTalk();
};
guide.addEventListener('toggle', () => {
  if (isAsking()) {
    showTalk();
    $('question').focus({ preventScroll: true });
  } else cover();
});
try {
  [talk, $('question').value] = JSON.parse(sessionStorage.guide);
  // The page was closed before the answer came.
  $('question').value ||= talk.find(one => !one.a && !one.wrong)?.q || '';
  talk = talk.filter(one => one.a || one.wrong);
} catch { /* Nothing yet. */ }

/**
 * "How can I improve?": the teacher comes to the front with one tip after the other, each with an example from the last day. The first ones are
 * measured and come at once. Meanwhile, one Claude looks at the day for better ones. The helper remembers what was said, so none comes twice.
 */
const lesson = $('lesson'), hasLesson = () => lesson.matches(':popover-open');
let learning = null, found = 0, noClaude = '', isTelling = false;
const thinking = (kind, words) => {
  const line = make('p', 'thinking ' + kind, words);
  line.append(make('i'), make('i'), make('i'));
  return line;
};
function learn() {
  // Closing the board does not stop it: what it finds is there the next time.
  return learning ||= (async () => {
    [found, noClaude] = [0, ''];
    try {
      const answer = await fetch('learn', { method: 'POST', signal: AbortSignal.timeout(200000) }), words = await answer.text();
      if (answer.ok) found = +words; else noClaude = words;
    } catch { noClaude = 'The classroom does not answer.'; }
    learning = null;
    showLearning();
  })();
}
function showLearning() {
  $('learning').replaceChildren(learning ? thinking('', 'Claude looks at your last day for more') : noClaude || 'Claude reads a summary of your last day for this. That uses some tokens.');
}
async function takeTip() {
  try {
    const answer = await fetch('tip', { method: 'POST', signal: AbortSignal.timeout(10000) });
    return answer.status === 200 ? await answer.json() : null;
  } catch { return null; }
}
async function nextTip(isFirst) {
  if (isTelling) return;
  isTelling = true;
  const next = $('next-tip'), box = $('tip');
  next.setAttribute('aria-disabled', true);
  let tip = await takeTip();
  if (isFirst) learn();
  showLearning();
  if (!tip) {
    if (!isFirst && !learning && (found || noClaude)) learn();
    if (learning) {
      box.replaceChildren(thinking('', 'Let me look at your last day'));
      showLearning();
      await learning;
      // Whoever has gone gets it the next time, and not nobody.
      if (!hasLesson()) {
        isTelling = false;
        next.setAttribute('aria-disabled', false);
        return;
      }
      tip = await takeTip();
    }
  }
  isTelling = false;
  next.setAttribute('aria-disabled', false);
  // Without a Claude, it can be asked again.
  next.hidden = !tip && !noClaude;
  if (!tip) return box.replaceChildren(make('h2', '', noClaude ? 'That is all I can see alone' : 'Nothing new right now'), make('p', '', 'Work on, and ask me again later. I never say the same thing twice.'));
  const part = (kind, head, words) => {
    const one = make('div', kind);
    one.append(make('b', '', head), words);
    return one;
  };
  lesson.scrollTop = 0;
  box.replaceChildren(make('h2', '', tip.title), part('', 'What I saw', tip.seen), part('try', 'Try this', tip.do), ...tip.say ? [part('say', 'Write it like this', tip.say)] : []);
}
$('improve').onclick = () => {
  lesson.showPopover(); // Which closes the questions.
  command({ do: 'lesson', name: 'How can I improve?' });
  $('tip').replaceChildren(thinking('', 'Let me look at your last day'));
  $('next-tip').hidden = false;
  nextTip(true);
};
$('next-tip').onclick = () => nextTip();
lesson.addEventListener('toggle', () => { if (!hasLesson()) command({ do: 'endLesson' }); });

/** What went wrong, to send it to somebody who can repair it. */
function failuresPart() {
  const copyAll = make('button', '', 'Copy failure log'), said = make('small', '', '.claude-classroom/bin/failures.txt in your home folder');
  copyAll.dataset.name = 'failures';
  said.setAttribute('role', 'status');
  copyAll.onclick = async () => {
    try {
      const all = await (await fetch('failures', { cache: 'no-store', signal: AbortSignal.timeout(5000) })).text();
      if (all) await navigator.clipboard.writeText(all);
      said.textContent = all ? 'Copied. Paste it to Claude, who can repair it.' : 'Nothing has failed so far.';
    } catch { said.textContent = 'It cannot be copied here. Open .claude-classroom/bin/failures.txt in your home folder.'; }
  };
  return [copyAll, said];
}

const explains = new Set(); // Which "?" are open
function themesCard(c) {
  const choice = make('div', 'choice'), scale = (devicePixelRatio || 1) * 0.8;
  const width = Math.round(110 * scale), height = Math.round(100 * scale);
  c.all.forEach((name, i) => {
    const b = control(undefined, { do: 'theme', name }, name === c.chosen ? 'chosen' : ''), picture = make('canvas');
    [picture.width, picture.height] = [width, height];
    const pixels = new Uint8ClampedArray(bytes(room.preview(i, width, height, scale), width * height * 4));
    picture.getContext('2d').putImageData(new ImageData(pixels, width, height), 0, 0);
    b.append(picture, name);
    choice.append(b);
  });
  const turn = (name, isOn, words, why) => {
    const line = make('label', 'switch'), box = make('input');
    [box.type, box.checked] = ['checkbox', isOn];
    box.dataset.name = name;
    box.onchange = () => command({ do: name, on: box.checked });
    line.append(make('span', '', words), box);
    return explained(line, name, why);
  };
  const group = (name, sign, ...parts) => {
    const box = make('section', 'group ' + name);
    box.append(make('h4', '', sign), ...parts);
    return box;
  };
  const turns = [turn('start', c.start, 'Start T3 Code in the classroom', 'T3 Code shows the classroom each time it starts. Without this, it starts with a new chat.')];
  // Not every computer has notes.
  if (c.notes !== null) turns.push(turn('notes', c.notes, 'Keep a reminder on my screen while a Claude needs me', 'A Claude can wait for your answer. A small note then stays on your screen until you answer, or close the note. Click it to go to that Claude.'));
  const serious = [turn('serious', c.serious, 'Serious mode', 'A calmer room: no sofa, no high fives, no waving, and a normal walk. "Remove Claude" takes the place of "Send to sofa".')];
  // Serious mode has none anyway.
  if (!c.serious) serious.push(turn('sofa', c.sofa, 'Sofa', 'Whoever is done rests on the sofa. Without it, "Remove Claude" takes the place of "Send to sofa", and they leave the room.'));
  serious.push(turn('files', c.files, 'Changed files', 'A button under "More" shows the files that a Claude edited itself, without those of its agents and commands.'));
  const suggests = turn('suggestions', c.suggestions, 'Boosts', 'Ready messages on the card of a Claude that make it work better. They are there while Advanced monitoring is on.');
  const watch = turn('watch', c.watch, 'Teacher checks', 'About every 3 minutes, a Claude reads the last steps of each Claude that works, and of its agents. If one hangs, goes in circles or off track, it lights up, with a message that you can send. With Suggestions on, it can also have a tip for that work. Each look costs a few thousand tokens. Nothing is sent without you.');
  if (c.watched) watch.append(make('small', '', c.watched));
  const isOn = c.way !== null, way = turn('way', isOn, 'Your way', 'It notices rules in what you decide, and you keep or drop them. If one matters for a Claude, its card has a question for it. Nothing is sent without you.');
  way.append(make('small', '', 'Asks what you would ask. Uses some of your Claude limit.'));
  if (c.way) way.append(make('small', '', c.way));
  if (isOn) way.append(control('Show your way', { do: 'showRules' }, 'show'));
  return [title('Settings'), group('look', 'Look', choice, ...serious), group('suggest', 'Suggestions', suggests, watch, way), group('start', 'Start and reminders', ...turns),
    group('far', 'Other computers', ...computers(c.computers)), group('trouble', 'When something went wrong', ...failuresPart())];
}

/** With a "?" that says more. */
function explained(line, name, words) {
  const both = make('div', 'line reminder'), ask = make('button', 'ask', '?'), why = make('p', 'why', words);
  ask.type = 'button';
  ask.title = 'What does this do?';
  ask.dataset.name = 'why ' + name;
  const show = () => {
    why.hidden = !explains.has(name);
    ask.setAttribute('aria-expanded', !why.hidden);
  };
  ask.onclick = () => {
    if (!explains.delete(name)) explains.add(name);
    show();
  };
  show();
  both.append(line, ask, why);
  return both;
}

/** Computers whose Claudes T3 Code tells about, and a line to connect one. */
let linking; // The same line for as long as the page is open: a card that is made anew takes nothing away
function computers(all) {
  if (!linking) {
    linking = make('form', 'link');
    const line = (hint, words, type = 'text') => {
      const one = make('input');
      [one.type, one.placeholder, one.maxLength, one.autocomplete, one.spellcheck] = [type, hint, 1000, 'off', false];
      one.setAttribute('aria-label', words);
      return one;
    };
    const input = line('Name or IP address', 'Name or IP address of the computer'), send = make('button', '', 'Connect'), said = make('small');
    const user = line('User name there', 'User name there'), password = line('Password', 'Password', 'password');
    // Only for a computer that asks for it.
    const login = on => user.hidden = password.hidden = !on;
    login(false);
    input.oninput = () => login(false);
    linking.fill = text => {
      input.value = text;
      login(false);
      linking.requestSubmit();
    };
    let isBusy = false;
    said.setAttribute('role', 'status');
    linking.onsubmit = async e => {
      e.preventDefault();
      if (isBusy || !input.value.trim()) return;
      isBusy = true;
      // Not `disabled`, which would take the keyboard away from it.
      send.setAttribute('aria-disabled', true);
      said.className = '';
      said.textContent = 'Connecting. This can take a minute.';
      const problem = await sendTo('', input.value, '', 'link', user.hidden ? {} : { user: user.value, password: password.value });
      password.value = '';
      if (problem.startsWith('Log in')) {
        login(true);
        (user.value ? password : user).focus();
      }
      isBusy = false;
      send.removeAttribute('aria-disabled');
      said.className = problem ? 'wrong' : '';
      said.textContent = problem;
      if (problem) said.scrollIntoView({ block: 'nearest' });
      if (!problem) {
        input.value = user.value = '';
        login(false);
      }
    };
    linking.append(input, send, user, password, said);
  }
  const list = make('div', 'computers');
  for (const one of all) {
    const line = make('div', 'line'), about = make('div'), remove = make('button', one.offer ? 'main' : '', one.offer ? 'Connect' : 'Remove');
    about.append(make('b', '', one.name), make('small', one.fine ? '' : 'wrong', one.state));
    remove.type = 'button';
    remove.dataset.name = (one.offer ? 'connect ' : 'remove ') + one.id;
    remove.setAttribute('aria-label', remove.textContent + ' ' + one.name);
    remove.onclick = async () => one.offer ? linking.fill(one.offer) : say(await sendTo(one.id, '', '', 'unlink'));
    line.append(about, remove);
    list.append(line);
  }
  return [make('p', 'quiet', 'Type its name or IP address.'), list, linking];
}

/** Who worked how long. The longest bar has all the room, and the others are as long beside it as their time is. */
let counting = 0;
function timelineCard(c) {
  const ranges = make('div', 'line'), key = make('div', 'key'), all = make('div', 'workers');
  for (const hours of [1, 4, 12]) ranges.append(control(hours === 1 ? '1 hour' : hours + ' hours', { do: 'showTimeline', hours }, hours === c.hours ? 'main' : ''));
  for (const [name, words] of [['worked', 'Worked'], ['waited', 'Waited for you']]) {
    const part = make('span');
    part.append(make('i', name), words);
    key.append(part);
  }
  count(c, all, '');
  return [title('Timeline'), ranges, key, all];
}
async function count(c, all, before) {
  let words = before;
  if (!asleep) {
    try {
      const answer = await fetch('work?hours=' + c.hours, { cache: 'no-store', signal: AbortSignal.timeout(10000) });
      if (answer.ok) words = await answer.text();
    } catch { /* The next time. */ }
  }
  if (card !== c) return;
  // Not under a finger that is just pressing.
  if (words !== before && !isPressing) {
    const rows = JSON.parse(words), longest = Math.max(...rows.map(r => r.worked + r.waited));
    const active = document.activeElement, focused = all.contains(active) ? nameOf(active) : '';
    all.replaceChildren(...(rows.length ? rows.map(r => worker(r, longest)) : [make('p', '', 'Nobody has worked in this time.')]));
    focusAgain(focused);
    before = words;
    cover();
  }
  clearTimeout(counting);
  counting = setTimeout(count, 5000, c, all, before);
}
function worker(r, longest) {
  const b = control(undefined, { do: 'select', key: r.key }, 'worker'), picture = make('canvas'), bar = make('span', 'bar'), said = make('span'), who = make('span', 'who');
  const scale = devicePixelRatio || 1, width = picture.width = picture.height = Math.round(44 * scale);
  const pixels = new Uint8ClampedArray(bytes(tell('face', r.key, width, scale), width * width * 4));
  picture.getContext('2d').putImageData(new ImageData(pixels, width, width), 0, 0);
  for (const name of ['worked', 'waited']) {
    if (r[name] < 1000) continue;
    const part = make('i', name);
    part.style.width = r[name] / longest * 100 + '%';
    bar.append(part);
  }
  said.append(make('b', '', r.workedFor));
  if (r.waitedFor) said.append(make('small', '', 'waited ' + r.waitedFor));
  who.append(make('b', '', r.name), bar);
  b.append(picture, who, said);
  b.dataset.name = r.key;
  b.title = `${r.name}: worked ${r.workedFor}, waited ${r.waitedFor || '0 s'} for you`;
  b.setAttribute('aria-label', b.title);
  b.disabled = !r.here; // It has left the room, and has no card any more.
  return b;
}

// The helper.

/** One after the other: a switch that is pressed twice would otherwise end as the slower of the two says. */
let sent = Promise.resolve();
function send(act) {
  const post = time => fetch('do', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(act), signal: AbortSignal.timeout(time) });
  // The chat comes to the front at once, also behind something slow.
  if (act.act === 'uncover') post(5000).catch(() => {});
  // The way to the sofa also settles a chat, perhaps on a computer that is slow. Nothing else waits for that, but the person hears if it failed.
  else if (act.act === 'dismiss' || act.act === 'return') post(30000).then(answer => answer.ok ? answer.text() : '').then(words => words && say(words)).catch(() => {});
  else sent = sent.then(() => post(5000)).catch(() => {});
}

/**
 * Shows a chat of T3 Code. Whether it came is only to be seen from here: this page is then no longer shown. So a click is never without an
 * answer. The helper also closes this page beside that chat, so that it does not stand in front of it.
 */
let going = null, hintTimer = 0;
async function openInT3(act) {
  const mine = going = { key: act.key, at: performance.now() };
  isPassed = false;
  sayOpening(OPENING);
  say('Opening in T3 Code…');
  let words;
  try {
    const answer = await fetch('do', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(act), signal: AbortSignal.timeout(30000) });
    words = answer.ok ? await answer.text() : 'This did not work. Close this page, open it again and click once more.';
  } catch {
    words = 'The classroom does not answer. Wait a moment and click again.';
  }
  if (!words && await isLeft(mine)) {
    // Whoever comes back finds the whole room again, where it was.
    if (going === mine && card?.key === act.key && !card.naming) command({ do: 'close' });
  } else {
    words ||= 'Is the chat not there? Click it in the list on the left of T3 Code.';
  }
  if (going !== mine) return;
  going = null;
  sayOpening(OPEN);
  say(words);
  if (isPassed) rest();
}
function sayOpening(words) {
  const button = cardBox.querySelector('.open');
  if (button) button.textContent = words;
}
function say(words) {
  hint = words;
  clearTimeout(hintTimer);
  if (words) hintTimer = setTimeout(() => say(''), 20000);
  showHeader();
}
/** Whether the page was left, also if somebody is back soon. Within 8 seconds: the first start of a program on a slow computer takes that long. A page that is not shown gets no frames. */
async function isLeft(mine) {
  const end = performance.now() + 8000;
  let drawn = true, missed = 0;
  while (performance.now() < end && missed < 2 && going === mine) {
    if (document.hidden || isPassed) return true;
    if (drawn) {
      [drawn, missed] = [false, 0];
      requestAnimationFrame(() => { drawn = true; });
    } else missed++;
    await new Promise(done => setTimeout(done, 400));
  }
  return missed >= 2;
}

/** The secret stands in the address at first. Once news come, the cookie has it, and a reload works without. */
function hideSecret() {
  if (location.search) history.replaceState(null, '', location.pathname);
}

/** The helper says something at least every 15 seconds. Some virus scanners hold that back, or lose it. */
const TOO_LONG = 40000;
let isOffline = false, goingOffline = 0, heardAt = Date.now();
let source = null, waited = false, silence = 0, version = '', isOld = false, quiet = 0, asking = 0;
/** Somebody is there. */
function hear() {
  heardAt = Date.now();
  clearTimeout(asking);
  asking = 0;
  listenOn();
  // Not while somebody writes, but as soon as they are done.
  if (isOld && !card?.naming && !isWriting()) location.reload();
}
function listenOn() {
  clearTimeout(quiet);
  quiet = asleep ? 0 : setTimeout(() => {
    connect();
    if (asking) return;
    lose();
    askForState();
  }, TOO_LONG);
}
/** Without the stream, until it works again. */
async function askForState() {
  if (asleep) return;
  const mine = asking = setTimeout(askForState, 5000);
  try {
    const answer = await fetch('state', { cache: 'no-store', signal: AbortSignal.timeout(5000) });
    const text = answer.ok && await answer.text();
    if (text && mine === asking && !asleep) take(text);
  } catch { /* The next time. */ }
}
function take(text) {
  state = text;
  isNew = true;
  const first = !connected;
  connected = true;
  heardAt = Date.now();
  isOffline = false;
  clearTimeout(goingOffline);
  clearTimeout(silence);
  silence = 0;
  if (first) showHeader();
  // The card does not wait for the picture of the room, which comes next. More than one in a picture would be work for nothing.
  if (canDraw() && performance.now() - heededAt > 15) safely(() => { heed(); listen(); });
  drawSoon();
}
function connect() {
  if (asleep) return;
  source?.close();
  source = new EventSource('events');
  listenOn();
  source.addEventListener('beat', hear);
  source.addEventListener('trouble', e => {
    hear();
    problem = e.data;
    showHeader();
  });
  source.addEventListener('hint', e => {
    hear();
    problem = '';
    say(e.data);
  });
  // After an update, the helper has another page than this one.
  source.addEventListener('page', e => {
    version ||= e.data;
    isOld = version !== e.data;
    hear();
    // A new helper does not know whose card is open.
    viewed = '';
    tellViewed();
  });
  source.onmessage = e => {
    hear();
    hideSecret();
    take(e.data);
  };
  source.onerror = () => {
    listenForLoss();
    // After some errors the browser gives up.
    if (source.readyState === EventSource.CLOSED) setTimeout(connect, 3000);
  };
}
/** A short gap is nothing to talk about. */
function listenForLoss() {
  silence ||= setTimeout(lose, 2500);
}
function lose() {
  silence = 0;
  connected = false;
  waited = true;
  showHeader();
  ask(); // Is anybody there?
  // The picture stands still in the middle of a movement. Nobody is to look busy like that for ever.
  clearTimeout(goingOffline);
  goingOffline = setTimeout(() => {
    if (connected || !room) return;
    isOffline = true;
    safely(() => room.offline());
    drawSoon();
  }, heardAt + 180000 - Date.now());
}

function measure([entry]) {
  const exact = entry.devicePixelContentBoxSize?.[0], scale = devicePixelRatio || 1;
  const about = [Math.round(innerWidth * scale), Math.round(innerHeight * scale)];
  // The browser that T3 Code runs on a server only plays a sharp screen, and tells the size without its scale.
  const isReal = exact && Math.abs(exact.inlineSize - about[0]) < 3 && Math.abs(exact.blockSize - about[1]) < 3;
  box = isReal ? [exact.inlineSize, exact.blockSize] : about;
  fit();
}
new ResizeObserver(measure).observe(canvas);
new ResizeObserver(cover).observe($('tools').parentNode);
try {
  // The same size can have more pixels on another screen.
  new ResizeObserver(measure).observe(canvas, { box: 'device-pixel-content-box' });
} catch { /* Some browsers do not know that. */ }
ask();
start();
