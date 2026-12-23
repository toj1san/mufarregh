'use strict';
const { core: { invoke }, event: { listen }, window: tw, dialog } = window.__TAURI__;
const $ = s => document.querySelector(s), $$ = s => [...document.querySelectorAll(s)];
const LANGS = [['mixed', 'مختلط / تلقائي'], ['ar', 'العربية'], ['en', 'الإنجليزية'], ['fr', 'الفرنسية'], ['es', 'الإسبانية'], ['de', 'الألمانية'], ['tr', 'التركية'], ['ur', 'الأردية'], ['hi', 'الهندية'], ['fa', 'الفارسية'], ['id', 'الإندونيسية'], ['bn', 'البنغالية'], ['tl', 'الفلبينية'], ['ru', 'الروسية'], ['zh', 'الصينية'], ['ja', 'اليابانية'], ['ko', 'الكورية'], ['it', 'الإيطالية'], ['pt', 'البرتغالية']];
const MODEL_TEXT = {
  nano: ['النموذج السريع', 'الأنسب للابتوبات والأجهزة بلا كرت شاشة، ويكتب أثناء التسجيل. دقته أقل، وقد يكتب كلمات أجنبية بحروف عربية. يدعم العربية والإنجليزية و12 لغة أخرى.'],
  large: ['النموذج الدقيق', 'أفضل دقة للكلام المختلط. يحتاج كرت شاشة ليكون سريعًا.'],
  turbo: ['النموذج المتوسط', 'أصغر من الدقيق وأسرع منه، لكنه بطيء على جهاز بلا كرت شاشة.'],
};
let S, B, jobs = [], cur = null, run = null, queue = [], nextId = 1, dl = {}, cancelling = false;

/* ---------- أدوات ---------- */
const el = (t, p = {}, ...c) => { const e = Object.assign(document.createElement(t), p); e.append(...c); return e; };
const clock = s => { s = Math.floor(s); const h = Math.floor(s / 3600), m = Math.floor(s % 3600 / 60), p = n => String(n).padStart(2, '0'); return (h ? h + ':' + p(m) : p(m)) + ':' + p(s % 60); };
const gb = n => n >= 1e9 ? (n / 1e9).toFixed(1) + ' جيجابايت' : Math.round(n / 1e6) + ' ميجابايت';
/** الامتداد وما يلاصقه يبقى من اليسار لليمين داخل الأسماء العربية */
const nice = n => n.replace(/[A-Za-z0-9(][A-Za-z0-9._()\-]*( \d[A-Za-z0-9._()\-]*)*\.[A-Za-z0-9]+$/, '\u2066$&\u2069');
const mins = n => n === 2 ? 'دقيقتين' : n <= 10 ? n + ' دقائق' : n + ' دقيقة';
let flashT; const flash = t => { $('#flash').textContent = t; clearTimeout(flashT); flashT = setTimeout(() => $('#flash').textContent = '', 6000); };
function notice(t) { $('#notice').textContent = t || ''; $('#notice').hidden = !t; }
const fail = e => ask('تعذّر إكمال العملية', String(e), [], [['حسنًا', 1]]);

/** نافذة سؤال. آخر زر هو الرجوع وهو نتيجة Escape. */
let askQ = Promise.resolve();
function ask(...a) { return askQ = askQ.then(() => askNow(...a)); } // سؤال واحد في كل مرة
function askNow(title, text, items, buttons) {
  return new Promise(res => {
    const d = $('#ask'), last = buttons.at(-1)[1]; let out = last;
    $('#askTitle').textContent = title; $('#askText').textContent = text;
    $('#askList').replaceChildren(...items.slice(0, 8).map(i => el('li', {}, el('bdi', { textContent: nice(i) }))), ...(items.length > 8 ? [el('li', { textContent: `و${items.length - 8} غيرها` })] : []));
    $('#askBtns').replaceChildren(...buttons.map(([t, v], i) => el('button', { textContent: t, autofocus: i === 0, onclick: () => { out = v; d.close(); } })));
    d.onclose = () => res(out); d.showModal();
  });
}

/* ---------- الإعدادات ---------- */
const dark = matchMedia('(prefers-color-scheme: dark)');
function look() {
  const t = S.theme === 'auto' ? (dark.matches ? 'dark' : 'light') : S.theme;
  document.documentElement.dataset.theme = t;
  document.documentElement.style.setProperty('--font', S.font + 'px');
  $('#themeBtn use').setAttribute('href', t === 'dark' ? '#i-sun' : '#i-moon');
  $('#themeBtn').title = t === 'dark' ? 'المظهر النهاري' : 'المظهر الليلي';
}
let saveT = Promise.resolve();
function set(o) { Object.assign(S, o); look(); fill(); saveT = saveT.then(() => invoke('save_settings', { settings: S })).then(r => { B.modelReady = r.modelReady; sync(); }).catch(fail); return saveT; }
function fill() {
  $('#lang').value = S.lang; $('#letters').value = S.letters; if (document.activeElement !== $('#terms')) $('#terms').value = S.terms;
  for (const n of ['theme', 'quality', 'accel', 'updates']) $$(`input[name=${n}]`).forEach(i => i.checked = i.value === S[n]);
  $$('input[name=fmt]').forEach(i => i.checked = S.formats.includes(i.value));
  for (const n of ['stamps', 'awake', 'open_folder']) $('#' + n).checked = S[n];
  $('#font').value = S.font; $('#fontOut').textContent = S.font; $('#threads').value = S.threads; $('#conflict').value = S.conflict;
  const names = { docx: 'Word', txt: 'txt', srt: 'srt' }, f = S.formats.map(x => names[x]).join(' و');
  $('#dest').replaceChildren(`يُحفظ ${f} `, ...(S.folder ? ['في ', el('bdi', { textContent: S.folder })] : ['بجانب المقطع']));
  $('#dest').title = S.folder;
  $('#folderNow').replaceChildren(S.folder ? el('bdi', { textContent: S.folder }) : 'بجانب المقطع الأصلي، وبنفس اسمه. أما التسجيل المباشر ففي مجلد \u2068Mufarregh\u2069 داخل المستندات');
  const fast = S.model === 'nano' && B.nanoLangs.includes(S.lang); $('#termsHint').textContent = fast ? '(لا يستخدمها النموذج السريع)' : '(اختياري، يحسّن الدقة)';
  $('#folderReset').hidden = !S.folder; $('#accelField').hidden = !B.gpuBuild;
}
function tab(n) { $$('[data-tab]').forEach(b => { b.setAttribute('aria-selected', b.dataset.tab === n); b.tabIndex = b.dataset.tab === n ? 0 : -1; }); $$('[data-pane]').forEach(p => p.hidden = p.dataset.pane !== n); }
function openSettings(t = 'look') { tab(t); drawModels(); if (!$('#settings').open) $('#settings').showModal(); }

/* ---------- النماذج ---------- */
function drawModels() {
  const rec = B.strong && S.accel !== 'cpu' ? 'large' : 'nano';
  const rows = () => [...B.models].sort(a => a.id === rec ? -1 : 1).map(m => {
    const [name, desc] = MODEL_TEXT[m.id], d = dl[m.id], on = S.model === m.id && m.ready, acts = el('div', { className: 'acts' });
    if (d?.on) acts.append(el('button', { textContent: 'إيقاف', onclick: () => invoke('stop_download') }));
    else if (!m.ready) acts.append(el('button', { textContent: m.partial ? 'إكمال التحميل' : 'تحميل', disabled: Object.values(dl).some(x => x.on), onclick: () => download(m.id) }));
    else {
      acts.append(on ? el('span', { className: 'use', textContent: 'مستخدم الآن' }) : el('button', { textContent: 'استخدام', disabled: !!run, onclick: () => set({ model: m.id }).then(drawModels) }));
      acts.append(el('button', { className: 'quiet', textContent: 'حذف', disabled: !!run, onclick: () => removeModel(m) }));
    }
    const r = el('div', { className: 'model' }, el('div', {}, el('b', { textContent: name }), ` ${gb(m.size)}${m.id === rec ? ' · المناسب لجهازك' : ''}`), acts, el('p', { className: 'muted', textContent: d?.on ? (d.have >= m.size ? 'التحقق من سلامة الملف…' : `حُمّل ${gb(d.have)} من ${gb(m.size)}`) : desc }));
    if (d?.on) { const i = el('i'); i.style.width = 100 * d.have / m.size + '%'; r.append(el('div', { className: 'bar' }, i)); }
    if (d?.error) r.append(el('p', { className: 'err', textContent: d.error }));
    return r;
  });
  const custom = () => S.model === 'custom' ? [el('div', { className: 'model' }, el('b', { textContent: 'ملف نموذج من جهازك' }), el('div', { className: 'acts' }, el('span', { className: 'use', textContent: B.modelReady ? 'مستخدم الآن' : 'الملف غير موجود' })), el('p', { className: 'muted' }, el('bdi', { textContent: S.model_path })))] : [];
  $('#models').replaceChildren(...custom(), ...rows()); $('#wModels').replaceChildren(...rows());
}
async function download(id) { try { dl[id] = { on: true, have: 0 }; await invoke('download_model', { id }); } catch (e) { dl[id] = { error: String(e) }; } drawModels(); }
async function removeModel(m) {
  if (!await ask('حذف النموذج', `سيُحذف ${MODEL_TEXT[m.id][0]} (${gb(m.size)}) من جهازك. يمكنك تحميله مرة أخرى لاحقًا.`, [], [['حذف', true], ['رجوع', false]])) return;
  try { await invoke('delete_model', { id: m.id }); } catch (e) { fail(e); }
  B.models = await invoke('list_models'); await set({}); drawModels();
}
async function pickModel() {
  const p = await dialog.open({ title: 'اختر ملف النموذج', filters: [{ name: 'نموذج whisper.cpp', extensions: ['bin', 'gguf'] }] });
  if (!p) return;
  if (!await invoke('check_model_file', { path: p })) return ask('ملف غير مناسب', 'هذا الملف ليس نموذجًا بصيغة whisper.cpp. يبدأ اسم الملف الصحيح عادة بـ ggml وينتهي بـ bin.', [], [['حسنًا', 1]]);
  await set({ model: 'custom', model_path: p }); drawModels(); if ($('#welcome').open) $('#welcome').close(); flash('النموذج جاهز');
}
listen('download', async ({ payload: p }) => {
  if (!p.end) { dl[p.id] = { on: true, have: p.have }; return drawModels(); }
  dl[p.id] = p.error ? { error: p.error } : {}; B.models = await invoke('list_models');
  if (p.ok) { if (!run) await set({ model: p.id }); if ($('#welcome').open) $('#welcome').close(); flash('النموذج جاهز'); }
  drawModels();
});

/* ---------- الملفات ---------- */
async function add(paths) {
  if (!paths?.length) return;
  const r = await invoke('expand', { paths }); let first, again = 0;
  for (const f of r.files) {
    const old = jobs.find(j => j.path.toLowerCase() === f.path.toLowerCase());
    if (old) { // أُرفق مرة ثانية: يعود إلى الانتظار ليُحوَّل من جديد
      first ??= old; again++;
      if (old !== run && old.state !== 'waiting') { const auto = run && !old.dirty; status(old, 'waiting', auto ? 'أُضيف مرة أخرى، يُحوَّل بعد الحالي' : 'أُضيف مرة أخرى، اضغط تحويل'); if (auto) queue.push(old); }
      continue;
    }
    const j = { id: nextId++, ...f, state: 'waiting', status: run ? 'في الانتظار، يُحوَّل بعد الحالي' : 'في الانتظار', segs: [], saved: [], text: null, dirty: false, duration: 0, pct: 0 };
    jobs.push(j); first ??= j; if (run) queue.push(j);
  }
  draw(); if (first) { first.li.scrollIntoView({ block: 'nearest' }); if (!run) await select(first); }
  if (again) flash(first === run ? 'هذا الملف يُحوَّل الآن' : 'الملف موجود في القائمة، وسيُحوَّل من جديد');
  if (r.bad.length) ask('ملفات غير مدعومة', 'لم تُضف هذه الملفات لأنها ليست صوتًا أو فيديو مدعومًا:', r.bad, [['حسنًا', 1]]);
}
async function browse() { await add(await dialog.open({ title: 'اختر المقاطع', multiple: true, filters: [{ name: 'صوت وفيديو', extensions: B.exts }] })); }
async function drop(j) {
  if (j === run) return;
  stash(); if (j.dirty && !await ask('تعديلات غير محفوظة', 'عدّلت هذا النص ولم تحفظه. هل تزيله من القائمة؟', [j.name], [['إزالة دون حفظ', true], ['رجوع', false]])) return;
  const i = jobs.indexOf(j); if (i < 0) return;
  jobs.splice(i, 1); queue = queue.filter(q => q !== j);
  if (cur === j) { cur = null; await select(jobs[Math.min(i, jobs.length - 1)] ?? null); } draw();
}
function row(j) {
  j.li ??= (() => {
    const li = el('li', { role: 'option', onclick: () => select(j), onkeydown: e => { if (e.key === 'Delete') drop(j); if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); select(j); } const s = { ArrowDown: 'nextSibling', ArrowUp: 'previousSibling' }[e.key]; if (s && li[s]) { e.preventDefault(); li[s].focus(); li[s].click(); } } });
    li.append(el('div', { className: 'name', title: j.path }, el('bdi', { textContent: nice(j.name) })), el('div', { className: 'st' }), el('button', { className: 'icon rm', ariaLabel: `إزالة ${j.name}`, title: 'إزالة من القائمة', onclick: e => { e.stopPropagation(); drop(j); } }), el('div', { className: 'bar' }, el('i')));
    li.querySelector('.rm').innerHTML = '<svg><use href="#i-x"/></svg>'; return li;
  })();
  const { li } = j; li.dataset.s = j.state; li.tabIndex = cur === j || (!cur && jobs[0] === j) ? 0 : -1; li.setAttribute('aria-selected', cur === j);
  li.querySelector('.st').textContent = j.status; li.querySelector('.rm').hidden = j === run;
  const b = li.querySelector('.bar'); b.hidden = j.state !== 'running'; b.classList.toggle('wait', j.pct == null); b.classList.toggle('level', !!j.live); b.firstChild.style.width = j.pct == null ? '' : j.pct + '%';
  return li;
}
function draw() { const l = $('#list'), want = jobs.map(row); if (want.length !== l.children.length || want.some((x, i) => l.children[i] !== x)) l.replaceChildren(...want); $('#files').classList.toggle('empty', !jobs.length); sync(); }
const status = (j, s, t) => { j.state = s; j.status = t; row(j); };

/* ---------- المحرر ---------- */
const ed = $('#editor');
const RTL = ['mixed', 'ar', 'fa', 'ur'];
/** علامات اتجاه لا تظهر: تُبقي رمز «C++» و«.NET» في مكانه، وتفصل الجملة العربية المنتهية بكلمة إنجليزية عن الإنجليزية بعدها. */
const pin = t => t.replace(/[^.!?؟…]*[.!?؟…]+(?=\s)/g, s => /[ء-ي]/.test(s) ? s + '\u200f' : s).replace(/([A-Za-z])([+#]+)/g, '$1$2\u200e').replace(/(^|\s)\.(?=[A-Za-z])/g, '$1\u200e.');
const plain = n => (n.innerText ?? n.textContent).replace(/\u00a0/g, ' ').replace(/[\u200e\u200f]/g, '');
const readEd = () => [...ed.childNodes].map(plain).join('\n');
function stash() { if (cur && cur !== run && ed.dataset.touched) { cur.text = readEd(); cur.dirty = true; } delete ed.dataset.touched; }
async function render(j, live) {
  const part = live && j.part, ps = j ? await invoke('layout', { segs: part ? [...j.segs, part] : j.segs, text: j.text }) : [];
  if (j !== cur) return;
  const low = ed.scrollHeight - ed.scrollTop - ed.clientHeight < 60;
  const dim = p => part && p === ps.at(-1) && p.text.endsWith(part.text) ? part.text.length : 0; // المؤقت باهت حتى يُثبَّت
  const same = (n, p) => n && n._t === p.text && n._s === p.start && n._d === dim(p);
  let i = 0; if (live) while (same(ed.childNodes[i], ps[i] ?? {})) i++;
  while (ed.childNodes.length > i) ed.lastChild.remove();
  for (const p of ps.slice(i)) { const n = el('p', { dir: p.rtl || (live && j === run && RTL.includes(S.lang)) ? 'rtl' : 'ltr', textContent: pin(p.text) }); n._t = p.text; n._s = p.start; n._d = dim(p); if (n._d) n.replaceChildren(pin(p.text.slice(0, -n._d)), el('span', { className: 'partial', textContent: pin(part.text) })); if (S.stamps) n.dataset.t = clock(p.start); ed.append(n); }
  if (!live) ed.scrollTop = 0; else if (low) ed.scrollTop = ed.scrollHeight;
}
async function select(j) { stash(); cur = j; jobs.forEach(row); await render(j); sync(); }
ed.addEventListener('input', () => { ed.dataset.touched = 1; $('#saveBtn').textContent = 'حفظ التعديلات'; if (!ed.firstElementChild) { const t = ed.textContent, p = el('p', { dir: 'rtl' }); p.textContent = t; if (!t) p.append(el('br')); ed.replaceChildren(p); getSelection().collapse(p, t ? 1 : 0); } });
ed.addEventListener('paste', e => { e.preventDefault(); document.execCommand('insertText', false, e.clipboardData.getData('text/plain')); });
ed.addEventListener('drop', e => e.preventDefault());

function sync() {
  const j = cur, busy = !!run, can = j && j.segs.length && j !== run;
  $('#go').textContent = run?.live && run.on && !run.end ? 'إيقاف التسجيل' : busy ? 'إلغاء' : 'تحويل'; $('#rec').hidden = busy; $('#go').disabled = busy ? cancelling : !jobs.length; $('#go').classList.toggle('stop', busy);
  $('#lang').disabled = busy; $('#letters').disabled = busy || !['mixed', 'ar'].includes(S.lang); $('#terms').disabled = busy || (S.model === 'nano' && B.nanoLangs.includes(S.lang));
  ed.contentEditable = !!can; $('#copyBtn').disabled = !(j && j.segs.length); $('#saveBtn').disabled = !can; $('#openBtn').disabled = !j;
  $('#saveBtn').textContent = j?.dirty || ed.dataset.touched ? 'حفظ التعديلات' : 'حفظ';
  $('#docTitle bdi').textContent = j ? nice(j.name) : 'النص';
  const m = []; if (j?.duration) m.push(`المدة ${clock(j.duration)}`); if (j?.saved.length) m.push('حُفظ باسم ' + j.saved.map(p => '\u2068' + nice(p.split('\\').pop()) + '\u2069').join(' و')); if (j?.warn) m.push(j.warn); if (j?.live && j.mic) m.push('\u2068' + j.mic + '\u2069');
  $('#docMeta').textContent = m.join(' · '); $('#clearBtn').disabled = !jobs.some(x => x.state === 'done');
}

/* ---------- التحويل ---------- */
async function start() {
  stash();
  let todo = jobs.filter(j => j.state === 'waiting');
  if (!todo.length) todo = jobs.filter(j => j.state !== 'done'); // إعادة ما فشل أو أُلغي
  if (!todo.length) {
    cur ?? await select(jobs[0]);
    if (!await ask('إعادة التحويل', 'كل الملفات محوّلة. هل تعيد تحويل هذا الملف بالإعدادات الحالية؟' + (cur.dirty ? ' ستفقد تعديلاتك غير المحفوظة عليه.' : ''), [cur.name], [['إعادة التحويل', true], ['رجوع', false]])) return;
    todo = [cur];
  }
  else {
    const lose = todo.filter(j => j.dirty);
    if (lose.length && !await ask('تعديلات غير محفوظة', 'إعادة التحويل ستمسح تعديلاتك غير المحفوظة على:', lose.map(j => j.name), [['رجوع', false], ['إعادة التحويل', true]].reverse())) return;
  }
  if (S.terms !== $('#terms').value) await set({ terms: $('#terms').value }); else await saveT;
  if (!B.modelReady) return welcome();
  const clash = await invoke('existing', { paths: todo.map(j => j.path) }); let over = [];
  if (clash.length && S.conflict === 'ask') {
    const a = await ask('توجد نتائج سابقة', 'هذه الملفات موجودة في مكان الحفظ. ماذا أفعل بها؟', clash.map(p => p.split('\\').pop()), [['حفظ بأسماء جديدة', 'new'], ['استبدالها', 'over'], ['رجوع', null]]);
    if (!a) return; if (a === 'over') over = clash;
  }
  todo.forEach(j => { j.over = over; status(j, 'waiting', 'في الانتظار'); });
  queue = todo; batch = []; if (S.awake) invoke('awake', { on: true }); next();
}
let batch = [];
async function next() {
  cancelling = false; run = null;
  const j = queue.shift();
  if (!j) { invoke('awake', { on: false }); draw(); if (S.open_folder && batch.length) invoke('reveal', { path: batch[0] }).catch(() => {}); return; }
  run = j; Object.assign(j, { live: false, part: null, segs: [], text: null, dirty: false, saved: [], warn: '', duration: 0, pct: null }); delete ed.dataset.touched;
  status(j, 'running', 'جارٍ التجهيز…'); cur = j; jobs.forEach(row); ed.replaceChildren(); sync(); j.li.scrollIntoView({ block: 'nearest' });
  try { await invoke('transcribe', { id: j.id, path: j.path }); } catch (e) { status(j, 'error', String(e)); next(); }
}
/** تسجيل من الميكروفون مع الكتابة أثناء الكلام. يُحفظ الصوت أولًا بأول، فيبقى حتى لو توقفت الكتابة. */
async function record() {
  if (run) return; stash();
  if (S.terms !== $('#terms').value) await set({ terms: $('#terms').value }); else await saveT;
  if (!B.modelReady) return welcome();
  const nano = B.models.find(m => m.id === 'nano'), slow = S.model !== 'nano' && !nano.ready && B.nanoLangs.includes(S.lang) && (!B.strong || S.accel === 'cpu');
  if (slow) {
    const a = await ask('الكتابة ستتأخر على هذا الجهاز', `النموذج الحالي يتأخر ثوانيَ كثيرة عن الكلام بلا كرت شاشة قوي. النموذج السريع (${gb(nano.size)}) يكتب أولًا بأول.`, [], [['تحميل النموذج السريع', 'dl'], ['التسجيل بالنموذج الحالي', 'go'], ['رجوع', null]]);
    if (a === 'dl') { openSettings('model'); return Object.values(dl).some(x => x.on) || nano.ready ? null : download('nano'); }
    if (a !== 'go') return;
  }
  if (run) return;
  let f; try { f = await invoke('new_recording'); } catch (e) { return fail(e); }
  const j = { id: nextId++, ...f, live: true, state: 'running', status: 'جارٍ تشغيل النموذج…', segs: [], saved: [], text: null, dirty: false, duration: 0, pct: null, peak: 0 };
  jobs.push(j); run = cur = j; cancelling = false; queue = []; batch = []; notice(''); if (S.awake) invoke('awake', { on: true });
  delete ed.dataset.touched; ed.replaceChildren(); draw(); j.li.scrollIntoView({ block: 'nearest' }); $('#go').focus();
  try { await invoke('record', { id: j.id, path: j.path }); } catch (e) { noRecord(j, String(e)); }
}
/** لم يبدأ التسجيل أصلًا: لا يبقى في القائمة ملف غير موجود. */
async function noRecord(j, msg) { jobs = jobs.filter(x => x !== j); if (cur === j) cur = null; await next(); await select(jobs.at(-1) ?? null); if (msg) ask('تعذّر التسجيل', msg, [], [['حسنًا', 1]]); }
function finish() { run.end = true; run.pct = null; status(run, 'running', 'يكتب آخر ما سمعه…'); sync(); invoke('finish'); }
/** أحداث التسجيل. يعيد true إذا عولج الحدث هنا. */
function onLive(j, m) {
  if (m.ev === 'mic') { j.on = true; j.mic = m.name; j.pct = 0; status(j, 'running', 'يستمع · 00:00'); sync(); }
  else if (m.ev === 'level') {
    j.duration = m.t; j.peak = Math.max(j.peak, m.level); if (j.end) return true;
    j.pct = Math.min(100, Math.sqrt(m.level) * 110);
    status(j, 'running', m.t > 4 && j.peak < .004 ? 'لا يصل صوت من الميكروفون. تأكد أنه غير مكتوم.' : `يستمع · ${clock(m.t)}`);
  }
  else if (m.ev === 'partial' || m.ev === 'segment') {
    const s = m.text ? { start: m.start, end: m.end, text: m.text } : null;
    if (m.ev === 'segment') { if (s) j.segs.push(s); j.part = null; } else j.part = s;
    live(j, 60);
  }
  else if (m.ev === 'cancelled' || (m.ev === 'error' && !j.on)) { j.part = null; if (!j.on) { noRecord(j, m.msg); return true; } return false; }
  else if (m.ev === 'done') { j.duration = m.duration; j.warn = m.warn || ''; j.part = null; return false; }
  else return false;
  return true;
}
let liveT; const live = (j, ms = 350) => { liveT ??= setTimeout(() => { liveT = null; if (cur === j && run === j) render(j, true); sync(); }, ms); };
listen('engine', async ({ payload: m }) => {
  const j = run;
  if (m.ev === 'loading') { if (j) status(j, 'running', 'جارٍ تشغيل النموذج…'); return; }
  if (m.ev === 'ready') { $('#engineState').textContent = m.gpu ? `يعمل على كرت الشاشة \u2068${m.device}\u2069` : 'يعمل على المعالج'; notice(m.note ? `${m.note}، لذلك يعمل التحويل على المعالج. النتيجة متقاربة لكن الوقت أطول.` : ''); return; }
  if (m.ev === 'fatal') { queue = []; if (j) status(j, 'error', m.msg); return next(); }
  if (!j || m.id !== j.id) return;
  if (cancelling && m.ev !== 'cancelled' && m.ev !== 'done' && m.ev !== 'error') return;
  if (j.live && onLive(j, m)) return;
  if (m.ev === 'decoding') status(j, 'running', 'جارٍ قراءة الصوت…');
  else if (m.ev === 'started') { j.duration = m.duration; j.warn = m.warn || ''; j.t0 = performance.now(); status(j, 'running', 'جارٍ التفريغ…'); sync(); }
  else if (m.ev === 'restart') { j.segs = []; j.pct = null; status(j, 'running', 'إعادة المحاولة على المعالج…'); render(j); }
  else if (m.ev === 'segment') {
    if (m.text) { j.segs.push({ start: m.start, end: m.end, text: m.text }); live(j); }
    const f = Math.min(1, m.done / j.duration); if (f * 100 < (j.pct ?? 0)) return; j.pct = f * 100;
    const el = (performance.now() - j.t0) / 1000, left = f > .02 && el > 8 ? el / f - el : 0;
    status(j, 'running', `${Math.floor(j.pct)}% · ${clock(m.done)} من ${clock(j.duration)}` + (left > 5 ? ` · يتبقى نحو ${left < 90 ? Math.ceil(left / 10) * 10 + ' ثانية' : mins(Math.ceil(left / 60))}` : ''));
  }
  else if (m.ev === 'error') { status(j, 'error', m.msg); if (cancelling) queue = []; const c = j; await next(); if (cur === c) await render(c); sync(); }
  else if (m.ev === 'cancelled') { status(j, 'cancelled', j.live ? 'أُوقفت الكتابة. التسجيل محفوظ، اضغط تحويل لكتابته.' : j.segs.length ? 'أُلغي. ما ظهر من النص لم يُحفظ.' : 'أُلغي'); const c = j; await next(); if (cur === c) await render(c); sync(); }
  else if (m.ev === 'done') {
    if (j.live && !j.segs.length) { status(j, 'done', 'لم يُسمع كلام. الصوت محفوظ.'); if (cur === j) await render(j, true); return next(); }
    const err = await write(j, j.over || []);
    status(j, err ? 'error' : 'done', err ? 'انتهى التفريغ لكن لم يُحفظ. ' + err : j.live ? `حُفظ التسجيل والنص · ${clock(j.duration)}` : j.segs.length ? `تم خلال ${clock(m.took)}` : 'لم يُعثر على كلام في هذا المقطع');
    if (cur === j) await render(j, true); next();
  }
});
async function cancel() { cancelling = true; for (const q of queue) status(q, 'cancelled', 'لم يُحوَّل'); queue = []; status(run, 'running', 'جارٍ الإلغاء…'); sync(); invoke('cancel'); }

/* ---------- الحفظ ---------- */
async function write(j, overwrite) {
  try {
    const r = await invoke('save', { req: { path: j.path, duration: j.duration, segs: j.segs, text: j.text, overwrite } });
    j.saved = r.saved; j.dirty = false; batch.push(...r.saved); if (r.locked) j.warn = 'الملف القديم مفتوح في برنامج آخر، فحُفظت النتيجة باسم جديد'; return null;
  } catch (e) { return String(e); }
}
async function save() {
  const j = cur; if (!j || j === run || !j.segs.length) return; stash();
  const ex = await invoke('existing', { paths: [j.path] }); let over = [];
  if (ex.length && S.conflict === 'ask') {
    const a = await ask('الملف موجود', 'يوجد ملف بهذا الاسم في مكان الحفظ:', ex.map(p => p.split('\\').pop()), [['حفظ باسم جديد', 'new'], ['استبداله', 'over'], ['رجوع', null]]);
    if (!a) return sync(); if (a === 'over') over = ex;
  }
  const err = await write(j, over); if (err) fail(err); else { if (j.state === 'error') status(j, 'done', 'تم الحفظ'); flash('تم الحفظ'); } sync();
}
/** يُنسخ مع اتجاهه: Word والبريد يقرآن dir، وبرامج المحادثة تأخذ الاتجاه من أول حرف، فتسبقه علامة لا تظهر. */
async function copy() {
  const ps = [...ed.children].map(p => ({ rtl: p.dir !== 'ltr', t: (p.dataset.t ? `[${p.dataset.t}] ` : '') + plain(p).trim() })).filter(p => p.t);
  const text = ps.map(p => (p.rtl ? '\u200f' : '') + p.t).join('\n\n'), html = ps.map(p => el('p', { dir: p.rtl ? 'rtl' : 'ltr', textContent: pin(p.t) }).outerHTML).join('');
  const blob = (type, s) => new Blob([s], { type });
  try { await navigator.clipboard.write([new ClipboardItem({ 'text/plain': blob('text/plain', text), 'text/html': blob('text/html', html) })]); } catch { await navigator.clipboard.writeText(text); }
  flash('نُسخ النص');
}
const welcome = () => { drawModels(); $('#welcome').showModal(); };

/* ---------- التحديث ---------- */
let upd = null, updT, updOff = false;
listen('update', ({ payload: p }) => { if (!updOff) { $('#update').hidden = false; $('#updNow').hidden = true; $('#updText').textContent = `إصدار جديد ${p.version} · يُحمَّل ${p.pct}%`; } $('#updState').textContent = `يُحمَّل الإصدار ${p.version}: ${p.pct}%`; });
const idle = () => !run && !jobs.length && !$('dialog[open]') && !Object.values(dl).some(x => x.on);
async function checkUpdate(manual) {
  if (upd && !manual) return; updOff = false; $('#updCheck').disabled = true; if (manual) $('#updState').textContent = 'جارٍ البحث…';
  try { upd = await invoke('check_update'); $('#updState').textContent = upd ? `الإصدار ${upd.version} جاهز للتثبيت` : 'لديك أحدث إصدار'; if (upd) offer(); }
  catch (e) { if (manual) $('#updState').textContent = String(e); if (!upd) $('#update').hidden = true; }
  $('#updCheck').disabled = false;
}
/** ينفَّذ تلقائيًا فقط إذا كان التطبيق خاليًا من أي عمل، وبعد مهلة يمكن إيقافها. */
function offer() {
  let left = S.updates === 'auto' && idle() ? 10 : 0; clearInterval(updT);
  const show = () => { $('#update').hidden = updOff; $('#updNow').hidden = false; $('#updText').textContent = left ? `الإصدار ${upd.version} جاهز. يُعاد تشغيل التطبيق لتثبيته خلال ${left} ثوانٍ` : `الإصدار ${upd.version} جاهز للتثبيت. يستغرق أقل من دقيقة.`; };
  show(); if (!left) return;
  updT = setInterval(() => { if (!idle()) { left = 0; clearInterval(updT); return show(); } if (--left) return show(); clearInterval(updT); applyUpdate(); }, 1000);
}
async function applyUpdate() {
  clearInterval(updT); stash();
  if (run) return ask('التحويل ما زال جاريًا', 'انتظر انتهاء التحويل ثم اضغط «تحديث الآن».', [], [['حسنًا', 1]]);
  const lose = jobs.filter(j => j.dirty);
  if (lose.length && !await ask('تعديلات غير محفوظة', 'سيُغلق التطبيق للتحديث. هل تتابع دون حفظ تعديلاتك؟', lose.map(j => j.name), [['تحديث دون حفظ', true], ['رجوع', false]])) return offer();
  $('#updNow').hidden = $('#updLater').hidden = true; $('#updText').textContent = 'يُثبَّت التحديث، وسيُفتح التطبيق من جديد…';
  try { await invoke('install_update'); } catch (e) { $('#updLater').hidden = false; $('#updNow').hidden = false; fail(e); offer(); }
}

/* ---------- البدء ---------- */
(async () => {
  B = await invoke('boot'); S = B.settings;
  $('#lang').append(...LANGS.map(([v, t]) => el('option', { value: v, textContent: t })));
  $('#threads').append(el('option', { value: 0, textContent: 'تلقائي' }), ...[...Array(B.cores)].map((_, i) => el('option', { value: i + 1, textContent: i + 1 })));
  $('#ver').textContent = 'الإصدار ' + B.version; look(); fill(); draw(); tab('look');
  dark.onchange = look;
  $('#themeBtn').onclick = () => set({ theme: document.documentElement.dataset.theme === 'dark' ? 'light' : 'dark' });
  $('#settingsBtn').onclick = () => openSettings();
  $$('[data-tab]').forEach(b => { b.onclick = () => tab(b.dataset.tab); b.onkeydown = e => { const s = { ArrowDown: 'nextElementSibling', ArrowUp: 'previousElementSibling' }[e.key]; if (s && b[s]) { e.preventDefault(); b[s].click(); b[s].focus(); } }; });
  $$('[data-close]').forEach(b => b.onclick = () => b.closest('dialog').close());
  $$('.seg input').forEach(i => i.onchange = () => set({ [i.name]: i.value }));
  $$('input[name=fmt]').forEach(i => i.onchange = () => { const f = $$('input[name=fmt]:checked').map(x => x.value); if (!f.length) i.checked = true; else set({ formats: f }); });
  for (const n of ['awake', 'open_folder']) $('#' + n).onchange = e => set({ [n]: e.target.checked });
  $('#stamps').onchange = async e => { stash(); await set({ stamps: e.target.checked }); render(cur); };
  $('#font').oninput = e => { S.font = +e.target.value; look(); $('#fontOut').textContent = S.font; }; $('#font').onchange = () => set({});
  $('#lang').onchange = async e => { await set({ lang: e.target.value }); sync(); }; $('#letters').onchange = e => set({ letters: e.target.value }); $('#terms').onchange = e => set({ terms: e.target.value });
  $('#threads').onchange = e => set({ threads: +e.target.value }); $('#conflict').onchange = e => set({ conflict: e.target.value });
  $('#folderPick').onclick = async () => { const d = await dialog.open({ directory: true, title: 'اختر مجلد الحفظ' }); if (d) set({ folder: d }); };
  $('#folderReset').onclick = () => set({ folder: '' });
  $('#customModel').onclick = $('#wCustom').onclick = pickModel;
  $('#dataBtn').onclick = () => invoke('reveal', { path: B.dataDir }).catch(fail);
  $('#resetBtn').onclick = async () => { if (await ask('إعادة الإعدادات الأصلية', 'ستعود كل الإعدادات إلى حالتها الأولى. النماذج ونتائجك السابقة تبقى كما هي.', [], [['إعادة الإعدادات', true], ['رجوع', false]])) set({ theme: 'auto', font: 18, lang: 'mixed', letters: 'own', terms: '', formats: ['docx'], stamps: false, folder: '', conflict: 'ask', accel: 'auto', quality: 'auto', updates: 'auto', threads: 0, open_folder: false, awake: true }); };
  $('#updNow').onclick = applyUpdate; $('#updLater').onclick = () => { updOff = true; clearInterval(updT); $('#update').hidden = true; }; $('#updCheck').onclick = () => checkUpdate(true);
  $('#pickBtn').onclick = $('#addBtn').onclick = browse;
  $('#clearBtn').onclick = async () => { for (const j of jobs.filter(x => x.state === 'done')) await drop(j); };
  $('#go').onclick = () => !run ? start() : run.live && run.on && !run.end ? finish() : cancel(); $('#rec').onclick = record;
  $('#copyBtn').onclick = copy; $('#saveBtn').onclick = save;
  $('#openBtn').onclick = () => invoke('reveal', { path: cur.saved[0] || S.folder || cur.path }).catch(fail);
  addEventListener('keydown', e => { if (!e.ctrlKey || $('dialog[open]')) return; if (e.code === 'KeyS') { e.preventDefault(); save(); } if (e.code === 'KeyO') { e.preventDefault(); browse(); } if (e.code === 'KeyR' || e.code === 'KeyP') e.preventDefault(); });
  addEventListener('contextmenu', e => { if (!e.target.closest('.editor, input')) e.preventDefault(); });
  const w = tw.getCurrentWindow();
  w.onDragDropEvent(({ payload: p }) => { $('#files').classList.toggle('hot', p.type === 'enter' || p.type === 'over'); if (p.type === 'drop' && !$('dialog[open]')) add(p.paths); });
  w.onCloseRequested(async e => {
    stash(); if (!run && !jobs.some(j => j.dirty)) { e.preventDefault(); return invoke('quit'); }
    e.preventDefault(); if ($('#ask').open) return;
    if (run?.live ? await ask('التسجيل ما زال جاريًا', 'إذا أغلقت التطبيق الآن فسيبقى ملف الصوت محفوظًا، لكن النص لن يُحفظ.', [], [['إغلاق على أي حال', true], ['متابعة التسجيل', false]])
      : run ? await ask('التحويل ما زال جاريًا', 'إذا أغلقت التطبيق الآن فسيتوقف التحويل ولن يُحفظ نص المقطع الحالي.', [], [['إغلاق على أي حال', true], ['متابعة التحويل', false]])
      : await ask('تعديلات غير محفوظة', 'لديك تعديلات لم تُحفظ. هل تغلق دون حفظها؟', jobs.filter(j => j.dirty).map(j => j.name), [['إغلاق دون حفظ', true], ['رجوع', false]])) invoke('quit');
  });
  listen('open-files', ({ payload }) => add(payload));
  await w.show();
  if (B.args.length) await add(B.args);
  if (B.modelReady && !S.hint && !B.strong && S.model !== 'nano' && !B.models.find(m => m.id === 'nano').ready) {
    set({ hint: true }); ask('نموذج أسرع لجهازك', 'جهازك بلا كرت شاشة قوي. النموذج السريع الجديد (528 ميجابايت) أسرع بنحو ثماني مرات على المعالج، ودقته أقل قليلًا. نموذجك الحالي يبقى كما هو.', [], [['تحميل النموذج السريع', true], ['لاحقًا', false]]).then(a => { if (a) { openSettings('model'); download('nano'); } });
  }
  if (!B.modelReady) welcome(); else (jobs.length ? $('#go') : $('#pickBtn')).focus();
  const auto = () => S.updates !== 'off' && checkUpdate(); setTimeout(auto, 3000); setInterval(auto, 6 * 3600e3);
})().catch(e => { document.body.textContent = 'تعذّر تشغيل الواجهة: ' + e; tw.getCurrentWindow().show(); });
