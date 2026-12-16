//! The media element and its controls live together, so play, pause and seeking
//! never have to wait for a game tick. Rust owns the queue and window geometry.
pub(super) const PAGE: &str = r##"<!doctype html>
<html><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1,maximum-scale=1,user-scalable=no">
<meta name="referrer" content="no-referrer">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; media-src https://googlevideo.com https://*.googlevideo.com; img-src https:">
<style>
/* 34 by 14 rem. UIKit resizes the whole viewport, including touch targets. */
* { box-sizing:border-box; -webkit-tap-highlight-color:transparent; -webkit-touch-callout:none }
html { font:2.941176vw -apple-system,system-ui,sans-serif; -webkit-text-size-adjust:none; -webkit-user-select:none; color:#fff }
body { margin:0; overflow:hidden }
main { width:100vw; height:100vh; overflow:hidden; padding:.7rem 1rem .3rem; border-radius:1.65rem;
  background:linear-gradient(115deg,rgba(50,27,47,.97),rgba(21,17,28,.97) 66%); box-shadow:inset 0 0 0 .1rem #ffffff20 }
header,.bar,nav,.tools,button,.art { display:flex; align-items:center }
header { height:4rem; gap:.85rem }
.art,.meta { touch-action:none; cursor:grab }
.art:active,.meta:active { cursor:grabbing }
.art { position:relative; flex:none; width:4rem; height:4rem; justify-content:center; border-radius:1rem;
  background:linear-gradient(145deg,#e6397a,#612049); overflow:hidden }
#cover { position:absolute; width:100%; height:100%; object-fit:cover; opacity:0 }
.meta { flex:1; min-width:0 }
#title,#artist { overflow:hidden; text-overflow:ellipsis; white-space:nowrap }
#title { font-size:1.42rem; font-weight:700; line-height:1.9rem }
#artist { font-size:1.15rem; color:#d0c4d1; line-height:1.6rem }
.tools { background:#ffffff0d; border-radius:1.6rem }
button { padding:0; margin:0; border:0; color:inherit; background:transparent; justify-content:center;
  border-radius:2rem; -webkit-appearance:none; touch-action:manipulation; position:relative }
button:active { background:#ffffff18; transform:scale(.93) }
button:focus-visible { outline:.17rem solid #ffc2dd }
svg { display:block; width:2rem; height:2rem; stroke:currentColor; fill:none; stroke-width:2; stroke-linecap:round; stroke-linejoin:round }
.tools button { width:3.2rem; height:3.2rem; color:#e2d8e3 }
.tools svg { width:1.7rem; height:1.7rem }
#move:before { content:''; position:absolute; left:0; width:.1rem; height:1.5rem; background:#ffffff20 }
.lyrics { height:2.9rem; display:grid; align-items:center; margin-top:.2rem; overflow:hidden; contain:paint }
.lyric-layer { grid-area:1/1; display:-webkit-box; -webkit-line-clamp:2; -webkit-box-orient:vertical; text-align:center;
  overflow:hidden; overflow-wrap:anywhere; color:#ffd6e7; font-size:1.22rem; line-height:1.4rem; font-weight:600 }
#line.hint { color:#c4b6c8; font-weight:400 }
#line-old { pointer-events:none; opacity:0 }
.word { --sung:0%; background:linear-gradient(to right,#ffe5f0 var(--sung),#aa8096 var(--sung));
  -webkit-background-clip:text; background-clip:text; -webkit-text-fill-color:transparent }
@media (prefers-reduced-motion:reduce) { button:active { transform:none } }
.bar { gap:.65rem; height:2.1rem; color:#d1c9d7; font-size:1.05rem; font-variant-numeric:tabular-nums }
#seek { min-width:0; flex:1; padding:0; margin:0; height:100%; -webkit-appearance:none; touch-action:none; background:none }
#seek::-webkit-slider-runnable-track { height:.36rem; border-radius:1rem;
  background:linear-gradient(to right,#ff649d var(--at,0%),#514351 var(--at,0%)) }
#seek::-webkit-slider-thumb { -webkit-appearance:none; width:1.08rem; height:1.08rem; border-radius:50%; margin-top:-.36rem; background:#fff }
nav { height:3.8rem; justify-content:space-evenly }
nav button { width:5rem; height:3.8rem }
#toggle { border-radius:50%; width:3.6rem; height:3.6rem; background:#e6397a }
#toggle:active { background:#fa5894 }
#toggle:not(.playing) .pause, #toggle.playing .play, #repeat:not(.one) span { display:none }
#shuffle,#repeat { color:#b9adbf }
#shuffle[aria-pressed=true],#repeat[aria-pressed=true] { color:#ff76a9 }
#repeat span { position:absolute; top:.25rem; right:.72rem; background:#ff76a9; font:700 1rem/1.3rem -apple-system,sans-serif;
  border-radius:50%; color:#260e1a; width:1.3rem }
</style></head><body>
<audio id="audio" playsinline preload="auto"></audio>
<main><header id="drag-area">
  <div class="art"><svg viewBox="0 0 24 24"><path d="M10 17V5l10-2v12M10 9l10-2"/><ellipse cx="7" cy="17" rx="3" ry="2.5"/><ellipse cx="17" cy="15" rx="3" ry="2.5"/></svg>
    <img id="cover" decoding="async" alt=""></div>
  <div class="meta"><div id="title" dir="auto"></div><div id="artist" dir="auto"></div></div>
  <div class="tools">
    <button id="smaller"><svg viewBox="0 0 24 24"><path d="M5 12h14"/></svg></button>
    <button id="larger"><svg viewBox="0 0 24 24"><path d="M5 12h14M12 5v14"/></svg></button>
    <button id="move"><svg viewBox="0 0 24 24"><path d="M2 12h20M12 2v20M9 5l3-3 3 3M9 19l3 3 3-3M5 9l-3 3 3 3M19 9l3 3-3 3"/></svg></button>
  </div>
</header>
<div class="lyrics"><div id="line" class="lyric-layer" dir="auto" aria-live="off"></div><div id="line-old" class="lyric-layer" dir="auto" aria-hidden="true"></div></div>
<div class="bar"><span id="elapsed">0:00</span><input type="range" id="seek" value="0" min="0" max="1" step="0.1" disabled><span id="duration">0:00</span></div>
<nav>
  <button id="shuffle"><svg viewBox="0 0 24 24"><path d="M3 6h1c7 0 8 12 15 12h2m-3-3 3 3-3 3M3 18h1c2 0 3.6-1 5-3M15 9c1.6-2 3-3 5-3h1m-3-3 3 3-3 3"/></svg></button>
  <button id="previous"><svg viewBox="0 0 24 24"><path d="M5 5v14M19 5 8 12l11 7Z" fill="currentColor"/></svg></button>
  <button id="toggle">
    <svg class="play" viewBox="0 0 24 24"><path d="M7 4v16l13-8Z" fill="currentColor"/></svg>
    <svg class="pause" viewBox="0 0 24 24"><path d="M8 5v14M16 5v14" stroke-width="4"/></svg>
  </button>
  <button id="next"><svg viewBox="0 0 24 24"><path d="M19 5v14M5 5l11 7-11 7Z" fill="currentColor"/></svg></button>
  <button id="repeat"><svg viewBox="0 0 24 24"><path d="M3 11V9a4 4 0 0 1 4-4h13m-3-3 3 3-3 3M21 13v2a4 4 0 0 1-4 4H4m3-3-3 3 3 3"/></svg><span>1</span></button>
</nav></main>
<script>
'use strict';
const byId = id => document.getElementById(id);
const audio = byId('audio'), seek = byId('seek'), toggle = byId('toggle');
const line = byId('line'), cover = byId('cover');
const actions = ['smaller','larger','move','previous','next','shuffle','repeat'];
let gen = 0, labels = {}, lines = null, duration = 0, hint = '';
let offsetMs = 0, hudVisible = false, lyricFrame = 0, lyricKey = '';
let currentWords = [], wordNodes = [], wordIndex = -2, wordPercent = -1;
let lyricAnimations = [];
const oldLine = byId('line-old');
const reducedMotion = window.matchMedia('(prefers-reduced-motion: reduce)');
let sourced = false, suspended = false, wanted = false, scrubbing = false;
let attempt = 0, seq = 0, recoveries = 0, refreshing = false, resumeAt = 0;
let restoring = false, stallTimer = 0, queuedRefresh = "";
const MAX_RECOVERIES = 2, STALL_MS = 15000;

// One outstanding title at a time. Preserve consecutive taps until Rust has
// consumed them, even when multiple actions arrive within the same tick.
const pending = [];
function publish() {
  document.title = pending.length ? JSON.stringify(pending[0]) : 'ot-ready';
}
function send(action) {
  if (!gen || pending.length >= 32) return false;
  pending.push([++seq,gen,action]);
  if (pending.length === 1) publish();
  return true;
}
for (const action of actions) byId(action).onclick = () => send(action);
function modes(m) {
  audio.loop = m.repeat === 'one';
  byId('shuffle').setAttribute('aria-pressed',String(m.shuffle));
  const repeat = byId('repeat');
  repeat.setAttribute('aria-pressed',String(m.repeat !== 'off'));
  repeat.classList.toggle('one',m.repeat === 'one');
  repeat.setAttribute('aria-label',m.repeat === 'off' ? labels.repeat : labels['repeat_' + m.repeat]);
}
function clock(t) {
  return Math.floor(t / 60) + ':' + String(Math.floor(t % 60)).padStart(2,'0');
}
function lyricIndexAt(ms) {
  let lo = 0, hi = lines?.length || 0;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (lines[mid][0] <= ms) lo = mid + 1;
    else hi = mid;
  }
  return lo - 1;
}
function cancelLineAnimations() {
  for (const animation of lyricAnimations) animation.cancel();
  lyricAnimations = [];
}
function transitionLine(previous, animate) {
  cancelLineAnimations();
  text(oldLine,'');
  if (!animate || reducedMotion.matches || !previous || !line.textContent) return;
  text(oldLine,previous);
  const easing = 'cubic-bezier(.22,1,.36,1)';
  lyricAnimations = [
    line.animate([
      { opacity:0.15,transform:'translateY(.65rem) scale(.98)',filter:'blur(2px)' },
      { opacity:1,transform:'translateY(0) scale(1)',filter:'blur(0)' },
    ],{ duration:320,easing }),
    oldLine.animate([
      { opacity:0.8,transform:'translateY(0)',filter:'blur(0)' },
      { opacity:0,transform:'translateY(-.55rem)',filter:'blur(2px)' },
    ],{ duration:200,easing }),
  ];
}
function updateWords(ms) {
  if (!wordNodes.length) return;
  let lo = 0, hi = currentWords.length;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (currentWords[mid][0] <= ms) lo = mid + 1;
    else hi = mid;
  }
  const active = lo - 1;
  if (active !== wordIndex) {
    for (let i = 0; i < wordNodes.length; ++i) {
      wordNodes[i].style.setProperty('--sung',i < active ? '100%' : '0%');
    }
    wordIndex = active;
    wordPercent = -1;
  }
  if (active < 0) return;
  const start = currentWords[active][0], end = currentWords[active + 1]?.[0];
  // Only real word timestamps define a sweep. A final word without an end
  // cue is highlighted at its timestamp; no guessed syllable timings.
  const percent = end > start ? Math.min(100,Math.max(0,100*(ms-start)/(end-start))) : 100;
  const step = reducedMotion.matches ? 100 : Math.round(percent*10)/10;
  if (step !== wordPercent) {
    wordNodes[active].style.setProperty('--sung',step + '%');
    wordPercent = step;
  }
}
function renderLyrics(t, animate = true) {
  if (!animate) cancelLineAnimations();
  const ms = t * 1000 - offsetMs;
  const info = hint || (lines?.length === 0 && 'no_lyrics');
  const index = info ? -1 : lyricIndexAt(ms);
  const key = info ? 'hint:' + info : 'line:' + index;
  if (key !== lyricKey) {
    const previous = line.textContent, wasHint = line.classList.contains('hint');
    lyricKey = key;
    currentWords = [];
    wordNodes = [];
    wordIndex = -2;
    wordPercent = -1;
    const row = index >= 0 ? lines[index] : null;
    const words = Array.isArray(row?.[2]) ? row[2] : [];
    line.replaceChildren();
    if (!info && words.length && words.map(word => word[1]).join('') === row[1]) {
      currentWords = words;
      for (const [, word] of words) {
        const span = document.createElement('span');
        span.className = 'word';
        span.textContent = word;
        line.appendChild(span);
        wordNodes.push(span);
      }
    } else {
      text(line,info ? labels[info] : row?.[1] || '');
    }
    line.classList.toggle('hint',!!info);
    transitionLine(previous,animate && !info && !wasHint);
  }
  updateWords(ms);
}
function canAnimateLyrics() {
  return hudVisible && !document.hidden && sourced && wanted && !suspended
    && !refreshing && !restoring && !scrubbing && !audio.seeking && !audio.paused && audio.readyState >= 3 && !!lines?.length;
}
function stopLyricClock() {
  if (lyricFrame) cancelAnimationFrame(lyricFrame);
  lyricFrame = 0;
}
function tickLyrics() {
  lyricFrame = 0;
  if (!canAnimateLyrics()) return;
  renderLyrics(audio.currentTime || 0);
  lyricFrame = requestAnimationFrame(tickLyrics);
}
function startLyricClock() {
  if (!lyricFrame && canAnimateLyrics()) lyricFrame = requestAnimationFrame(tickLyrics);
}
function visibilityChanged() {
  stopLyricClock();
  if (!hudVisible || document.hidden) cancelLineAnimations();
  else {
    renderLyrics(restoring || refreshing ? resumeAt : audio.currentTime || 0,false);
    startLyricClock();
  }
}
document.addEventListener('visibilitychange',visibilityChanged);
reducedMotion.addEventListener('change',() => {
  cancelLineAnimations();
  wordPercent = -1;
  progress(false);
});
function text(el, value) {
  if (el.textContent !== value) el.textContent = value;
}
function progress(animate = true) {
  const t = scrubbing ? Number(seek.value) : restoring || refreshing ? resumeAt : sourced ? audio.currentTime || 0 : resumeAt;
  if (!scrubbing) seek.value = t;
  seek.style.setProperty('--at',(duration ? Math.min(100,100*t/duration) : 0) + '%');
  text(byId('elapsed'),clock(t));
  renderLyrics(t,animate && !scrubbing);
}
function render() {
  const active = wanted && !suspended;
  toggle.classList.toggle('playing',active);
  toggle.setAttribute('aria-label',hint === 'unavailable' ? labels.retry : active ? labels.pause : labels.play);
  seek.disabled = !sourced || restoring || !audio.readyState || !duration;
  seek.max = duration || 1;
  text(byId('duration'),clock(duration));
  progress();
}
function clearStall() {
  if (stallTimer) clearTimeout(stallTimer);
  stallTimer = 0;
}
function watchStall() {
  if (stallTimer || !wanted || suspended || !sourced) return;
  const token = attempt;
  stallTimer = setTimeout(() => {
    stallTimer = 0;
    if (token === attempt && wanted && !suspended && sourced) fail();
  },STALL_MS);
}
function releaseSource() {
  stopLyricClock();
  ++attempt;
  clearStall();
  if (sourced && !restoring && Number.isFinite(audio.currentTime) && audio.currentTime >= 0) {
    resumeAt = audio.currentTime;
  }
  sourced = scrubbing = restoring = false;
  audio.pause();
  if (audio.getAttribute('src')) {
    audio.removeAttribute('src');
    audio.load();
  }
}
function refresh(manual) {
  if (refreshing) return;
  releaseSource();
  refreshing = true;
  hint = 'loading';
  if (manual) {
    recoveries = 0;
    wanted = true;
  }
  render();
  const action = manual ? 'retry' : 'refresh';
  if (!send(action)) queuedRefresh = action;
}
function fail() {
  if (refreshing) return;
  // Both the rejected play promise and media error can describe the same
  // failure. releaseSource invalidates that promise before requesting a URL.
  if (recoveries < MAX_RECOVERIES) {
    ++recoveries;
    refresh(false);
    return;
  }
  releaseSource();
  wanted = false;
  hint = 'unavailable';
  render();
}
function transport() {
  stopLyricClock();
  const token = ++attempt;
  clearStall();
  if (wanted && !suspended && sourced && !restoring) {
    if (audio.ended) audio.currentTime = 0;
    audio.play().catch(error => {
      if (token !== attempt || error.name === 'AbortError') return;
      if (error.name !== 'NotAllowedError') return fail();
      wanted = false;
      stopLyricClock();
      hint = 'play_hint';
      render();
    });
    watchStall();
  } else {
    audio.pause();
    if (hint === 'loading' && !wanted && !refreshing) hint = '';
    // A refreshed URL may still be loading metadata while paused.
    if (restoring) watchStall();
  }
  render();
  startLyricClock();
}
toggle.onclick = () => {
  if (!gen) return;
  if (hint === 'unavailable') return refresh(true);
  wanted = !wanted;
  if (hint === 'play_hint') hint = '';
  transport();
};
seek.oninput = () => {
  if (seek.disabled) return;
  scrubbing = true;
  stopLyricClock();
  progress(false);
};
seek.onchange = () => {
  scrubbing = false;
  if (!seek.disabled) audio.currentTime = Number(seek.value);
  progress(false);
  startLyricClock();
};
seek.onpointercancel = () => { scrubbing = false; progress(false); startLyricClock(); };
cover.onload = () => { cover.style.opacity = 1; };
cover.onerror = () => { cover.style.opacity = 0; };
audio.onloadedmetadata = audio.ondurationchange = () => {
  if (!sourced || !audio.readyState) return;
  if (Number.isFinite(audio.duration) && audio.duration > 0) duration = audio.duration;
  if (restoring) {
    restoring = false;
    if (resumeAt > 0) audio.currentTime = Math.min(resumeAt,Math.max(0,duration - 0.05));
    hint = '';
    transport();
  }
  render();
};
audio.ontimeupdate = () => {
  // Safari can emit a final timeupdate for an old load. It must not cancel
  // the startup timeout until the current stream is actually playing.
  if (sourced && !restoring && !audio.paused && audio.readyState >= 3) clearStall();
  progress();
  startLyricClock();
};
audio.onseeking = () => { stopLyricClock(); progress(false); };
audio.onseeked = () => { progress(false); startLyricClock(); };
audio.onwaiting = audio.onstalled = watchStall;
audio.onplaying = () => {
  if (!sourced || suspended || audio.paused || restoring) return;
  clearStall();
  hint = '';
  wanted = true;
  render();
  startLyricClock();
};
audio.onpause = () => {
  if (!sourced || suspended || !audio.paused || audio.ended || audio.error || restoring) return;
  clearStall();
  stopLyricClock();
  wanted = false;
  render();
};
audio.onerror = () => { if (sourced && audio.error) fail(); };
audio.onended = () => {
  if (!sourced || !audio.ended || restoring) return;
  clearStall();
  stopLyricClock();
  wanted = false;
  render();
  send('ended');
};
function track(m) {
  releaseSource();
  cancelLineAnimations();
  text(oldLine,'');
  lyricKey = '';
  offsetMs = Number.isInteger(m.offset_ms) ? Math.max(-10000,Math.min(10000,m.offset_ms)) : 0;
  gen = m.gen;
  refreshing = false;
  queuedRefresh = '';
  recoveries = resumeAt = 0;
  wanted = true;
  hint = 'loading';
  labels = m.labels;
  duration = m.duration;
  lines = null;
  text(byId('title'),m.title);
  text(byId('artist'),m.artist);
  if (cover.getAttribute('src') !== m.cover) {
    cover.style.opacity = 0;
    cover.src = m.cover;
  }
  for (const id of actions.concat('seek')) byId(id).setAttribute('aria-label',labels[id]);
  byId('drag-area').setAttribute('title',labels.drag_hint || '');
  modes(m);
  render();
}
window.overtone = m => {
  if (m.type === 'ack') {
    if (pending.length && m.seq === pending[0][0]) {
      pending.shift();
      if (queuedRefresh) {
        const action = queuedRefresh;
        queuedRefresh = '';
        send(action);
      }
      publish();
    }
  } else if (m.type === 'visibility') {
    hudVisible = !!m.value;
    visibilityChanged();
  } else if (m.gen === gen && m.type === 'timing') {
    if (!Number.isInteger(m.offset_ms)) return;
    offsetMs = Math.max(-10000,Math.min(10000,m.offset_ms));
    progress(false);
    startLyricClock();
  } else if (m.type === 'suspend') {
    if (suspended === m.value) return;
    suspended = m.value;
    if (gen) transport();
  } else if (m.type === 'modes') {
    modes(m);
  } else if (m.type === 'track') {
    if (m.gen > gen) track(m);
  } else if (m.gen === gen && m.type === 'stream') {
    refreshing = false;
    if (!m.url) return fail();
    sourced = true;
    restoring = resumeAt > 0;
    audio.src = m.url;
    if (restoring) audio.load();
    transport();
  } else if (m.gen === gen && m.type === 'lyrics') {
    lines = m.lines;
    lyricKey = '';
    progress(false);
    startLyricClock();
  }
};
publish();
</script></body></html>"##;
