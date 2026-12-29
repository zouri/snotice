const $ = (id) => document.getElementById(id),
  app = $('app'),
  effects = ['系统通知', '边缘闪光', '全屏闪光', '弹幕', '提示音'],
  items = [];
const esc = (s) => String(s).replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('"', '&quot;');
let d, timer;
function note(s) {
  if ($('connection')?.open) {
    $('serviceError').textContent = s;
    return;
  }
  $('toast').textContent = s;
  clearTimeout(timer);
  timer = setTimeout(() => ($('toast').textContent = ''), 2600);
}
function editor(i = -1) {
  d = structuredClone(
    items[i] || {
      name: '',
      fx: [0],
      fields: [
        ['project', 'SNotice', true],
        ['version', '1.2.0', false],
      ],
      body: '{project} {version} 构建完成',
    },
  );
  d.i = i;
  d.enabled ??= true;
  d.cfg = { ...defaults, ...d.cfg };
  app.innerHTML =
    '<div class="row"><h2>' +
    (i < 0 ? '新建' : '编辑') +
    ' HTTP 触发器</h2><button onclick="list()">我的触发器 (' +
    items.length +
    ')</button></div><div class="row"><h3 class="grow">触发器名称</h3><label class="switchrow">启用<input type="checkbox" ' +
    (d.enabled !== false ? 'checked' : '') +
    ' onchange="d.enabled=this.checked"></label></div><input class="wide" id="name" placeholder="例如：构建完成" value="' +
    esc(d.name) +
    '" oninput="preview()"><div id="params"><div class="row"><h3 style="flex:1">输入参数</h3><button onclick="add()">＋ 添加字段</button></div><div class="fieldhead"><span>字段名</span><span>类型</span><span>示例值</span><span>默认值</span><span></span></div><div id="fields"></div></div><h3>通知效果　<small>可多选，同时触发</small></h3><div class="row" id="fx"></div><div id="config"></div><h3>通知内容　<small>标题和弹幕也可使用 {字段名}</small></h3><input class="wide" id="body" value="' +
    esc(d.body) +
    '" oninput="preview()"><p id="chips"></p><div class="preview" id="preview"></div><button style="margin-top:10px" onclick="playSample()">预览全部效果</button> <button onclick="stopEffects()">停止</button><footer><button onclick="list()">取消</button><button class="primary" onclick="save()">' +
    (i < 0 ? '创建触发器' : '保存修改') +
    '</button></footer>';
  draw();
  renderEffects();
  setup(d.fx[0]);
}
function labels(a) {
  return a.fx.map((i) => effects[i]).join(' + ');
}
function choose(n) {
  if (d.fx.includes(n)) {
    if (d.fx.length === 1) return note('至少保留一种通知效果');
    d.fx = d.fx.filter((i) => i !== n);
  } else d.fx.push(n);
  d.fx.sort();
  renderEffects();
  setup(d.fx.includes(n) ? n : active);
  preview();
}
function renderEffects() {
  $('fx').innerHTML = effects
    .map(
      (s, i) =>
        '<button aria-pressed="' +
        d.fx.includes(i) +
        '" class="fx ' +
        (d.fx.includes(i) ? 'on' : '') +
        '" onclick="choose(' +
        i +
        ')">' +
        effectIcons[i] +
        s +
        (d.fx.includes(i) ? checkIcon : '') +
        '</button>',
    )
    .join('');
}
function add() {
  d.fields.push(['', '', true]);
  draw();
}
const types = { string: '文本', number: '数字', boolean: '布尔值' };
function parseValue(v, t = 'string') {
  if (t === 'string') return v;
  if (t === 'number') return Number(v);
  return v === 'true';
}
function examplesForRequest() {
  return Object.fromEntries(d.fields.filter((f) => f[1].trim()).map(([k, v, , t]) => [k, parseValue(v, t)]));
}
function draw() {
  $('fields').innerHTML = d.fields
    .map(
      ([k, v, r, t = 'string', fallback = ''], i) =>
        '<div class="row field"><input type=text placeholder="字段名" aria-label="字段名" value="' +
        esc(k) +
        '" oninput="d.fields[' +
        i +
        '][0]=this.value;preview()"><select aria-label="类型" onchange="d.fields[' +
        i +
        '][3]=this.value;preview()">' +
        Object.entries(types)
          .map(
            ([v, label]) =>
              '<option value="' + v + '" ' + (t === v ? 'selected' : '') + '>' + label + '</option>',
          )
          .join('') +
        '</select><input type=text aria-label="示例值" placeholder="示例值" value="' +
        esc(v) +
        '" oninput="d.fields[' +
        i +
        '][1]=this.value;preview()"><input type=text placeholder="' +
        (r ? '' : '默认值') +
        '" aria-label="默认值" ' +
        (r ? 'disabled' : '') +
        ' value="' +
        esc(r ? '' : fallback) +
        '" oninput="d.fields[' +
        i +
        '][4]=this.value;d.fields[' +
        i +
        '][3]??=\x27string\x27;preview()"><label><input type=checkbox ' +
        (r ? 'checked' : '') +
        ' onchange="d.fields[' +
        i +
        '][2]=this.checked;draw()">必填</label><button class="remove" aria-label="移除字段" title="移除字段" onclick="d.fields.splice(' +
        i +
        ',1);draw()">×</button></div>',
    )
    .join('');
  preview();
}
function content() {
  return d.body.replace(/\{([^{}]+)\}/g, (_, k) => d.fields.find((f) => f[0] === k)?.[1] || '').trim();
}
function insert(i) {
  let b = $('body');
  b.setRangeText('{' + d.fields[i][0] + '}', b.selectionStart, b.selectionEnd, 'end');
  b.focus();
  preview();
}
function preview() {
  d.name = $('name').value.trim();
  d.body = $('body').value;
  $('chips').innerHTML = d.fields
    .map(([k], i) => (k ? '<button onclick="insert(' + i + ')">{' + esc(k) + '}</button> ' : ''))
    .join('');
  $('preview').innerHTML =
    '<small>效果预览 · ' +
    labels(d) +
    '</small><br><strong>' +
    esc(sample().title) +
    '</strong>　' +
    esc(sample().body) +
    (d.fx.includes(3) ? '<br>弹幕：' + esc(sample().line) : '');
}
function copyText(c) {
  let u = $('url').textContent;
  try {
    call(
      'copy',
      c && d.type
        ? $('json').textContent
        : c
          ? 'curl ' +
            u +
            " -H 'Content-Type: application/json' -d '" +
            $('json').textContent.replaceAll("'", "'\\''") +
            "'"
          : u,
    );
    note('已复制');
  } catch {
    note('复制失败');
  }
}
function call(...request) {
  const result = JSON.parse(prompt('snotice', JSON.stringify(request)) || 'null');
  if (!result || result.error) throw Error(result?.error || '主进程连接中断');
  return result.value;
}
function uuid() {
  return Array.from(crypto.getRandomValues(new Uint8Array(16)), (b) => b.toString(16).padStart(2, '0')).join(
    '',
  );
}
const pref = {},
  broker = {},
  groups = [],
  remotes = [];
let saved = {},
  allLogs = [],
  runtime = {};
function restore(c) {
  saved = c;
  Object.assign(defaults, {
    edgeStyle: c.defaultEdgeStyle ?? 'sweep',
    edgeOpacity: Math.round((c.defaultFlashEdgeOpacity ?? 0.92) * 100),
    inkOpacity: Math.round((c.barrageOpacity ?? 1) * 100),
  });
  Object.assign(pref, {
    httpOn: c.httpOn,
    paused: !c.showNotifications,
    muted: !c.showSound,
    showFlash: c.showFlash,
    showBarrage: c.showBarrage,
    display: c.display,
    previewSeconds: c.previewSeconds,
    login: c.autoLaunchOnLogin,
    host: c.bind,
    allow: c.allow,
    theme: { dark: '深色', light: '浅色' }[c.appearance] || '自动',
  });
  const services = structuredClone(c.services);
  for (const k of Object.keys(broker)) delete broker[k];
  Object.assign(broker, services.broker);
  // A failed save must not detach the service currently being edited.
  for (const [list, original] of [
    [groups, services.groups],
    [remotes, services.remotes],
  ]) {
    list.splice(
      0,
      list.length,
      ...original.map((value) => Object.assign(list.find((e) => e.id === value.id) || {}, value)),
    );
  }
}
function reloadWorkspace(index) {
  restore(call('config'));
  items.splice(0, items.length, ...structuredClone(saved.hooks));
  for (const a of items) {
    a.cfg = { ...defaults, ...a.cfg };
    a.logs = [];
  }
  runtime = call('triggers');
  theme();
  go(index);
}
function persist() {
  const hooks = items.map(({ logs, i, ...hook }) => hook);
  try {
    call('save', 'hooks', hooks);
    saved.hooks = structuredClone(hooks);
    runtime.hotkeyErrors = [];
    return true;
  } catch (e) {
    items.splice(0, items.length, ...structuredClone(saved.hooks));
    readLogs();
    if ($('rows')) rows();
    else if ($('simulate')) detail(d.i);
    else if (d?.i >= items.length) d.i = -1;
    note(e.message);
    return false;
  }
}
function storePref() {
  try {
    const services = { broker, groups, remotes };
    if (
      Object.keys(services).some((k) => JSON.stringify(services[k]) !== JSON.stringify(saved.services[k]))
    ) {
      call('save', 'services', services);
    }
    if (pref.host !== saved.bind || pref.allow !== saved.allow) call('network', pref.host, pref.allow);
    if (pref.login !== saved.autoLaunchOnLogin) call('login', pref.login);
    const values = {
      httpOn: pref.httpOn,
      showNotifications: !pref.paused,
      showSound: !pref.muted,
      showFlash: pref.showFlash,
      showBarrage: pref.showBarrage,
      display: pref.display,
      previewSeconds: pref.previewSeconds,
      appearance: ['system', 'light', 'dark'][themeModes.indexOf(pref.theme)],
    };
    for (const [key, v] of Object.entries(values)) if (v !== (saved[key] ?? 'system')) call('save', key, v);
    restore(call('config'));
    theme();
    nav();
    return true;
  } catch (e) {
    restore(call('config'));
    if (!$('connection')?.open) {
      if (page === 4) refreshServices();
      else if (page === 2) general();
      else if ($('rows')) list();
    }
    note(e.message);
    return false;
  }
}
function readLogs() {
  const byId = new Map(items.map((a) => [a.id, a]));
  for (const a of items) a.logs = [];
  allLogs = call('logs', false).map((r, index) => {
    const a = byId.get(r.hook);
    const l = {
      source: { MQTT: 'MQTT', UDP: '局域网组播', HOTKEY: '快捷键' }[r.method] || 'HTTP',
      code: r.code,
      name: a?.name || r.path,
      time: r.time,
      stamp: -index,
      msg: r.method + ' · ' + r.code + ' · ' + r.elapsed_ms.toFixed(2) + ' ms',
      raw: r.path + '\n' + r.peer,
    };
    a?.logs.push(l);
    return l;
  });
}
function refreshStatus() {
  runtime = call('triggers');
  const c = call('config');
  if (c.showNotifications !== saved.showNotifications || c.showSound !== saved.showSound) {
    saved.showNotifications = c.showNotifications;
    saved.showSound = c.showSound;
    pref.paused = !c.showNotifications;
    pref.muted = !c.showSound;
    if (page === 2) general();
    else if ($('rows')) list();
  }
  if (page === 4 && !$('connection')?.open) refreshServices();
}
function playSample(set = d.fx) {
  try {
    const { logs, ...rule } = d;
    call('sample', { ...rule, name: rule.name || '预览', fx: set });
    note('已提交预览');
  } catch (e) {
    note(e.message);
  }
}
function stopEffects() {
  call('stop');
}
async function fire() {
  const output = $('result'),
    submit = $('simulate').querySelector('.primary');
  submit.disabled = true;
  try {
    const raw = $('input')?.value ?? '{}';
    call('test', d.id, raw, $('origin')?.value.trim() || '127.0.0.1');
    output.textContent = '正在测试…';
    let result;
    while (!result) {
      await new Promise((resolve) => setTimeout(resolve, 200));
      if (!output.isConnected) return;
      result = call('test-result');
    }
    output.textContent = result;
    readLogs();
    $('recent').innerHTML = records(d.logs);
  } catch (e) {
    output.textContent = e.message;
  } finally {
    submit.disabled = false;
  }
}
function updateLogs() {
  if (document.hidden) return;
  if ($('logList') || $('recent') || $('rows')) {
    const old = JSON.stringify(allLogs);
    readLogs();
    if (JSON.stringify(allLogs) === old) return;
    if ($('logList')) logs();
    if ($('recent')) $('recent').innerHTML = records(d.logs);
    if ($('rows')) rows();
  }
}
function status(a) {
  if (hotkeyFailed(a)) return '<span class="danger">快捷键注册失败</span>';
  if (blocked(a) && a.enabled) return '<span class="muted">服务已停用</span>';
  return a.enabled && !pref.paused
    ? '<span class="green">● 等待触发</span>'
    : '<span class="muted">Ⅱ 已暂停</span>';
}
function setEnabled(i, input) {
  items[i].enabled = input.checked;
  if (!persist()) return;
  rows();
  const target = $('switch-' + i) || $('filter');
  target.focus({ preventScroll: true });
}
function rows() {
  $('counts').textContent =
    items.length +
    ' 个触发器　·　' +
    items.filter((a) => a.enabled).length +
    ' 个已启用' +
    (pref.paused ? '　·　全局已暂停' : '');
  $('rows').innerHTML =
    items
      .map((a, i) => {
        if ($('sourceFilter').selectedIndex && $('sourceFilter').selectedIndex !== a.type + 1) return '';
        if (
          !a.name.toLowerCase().includes($('search').value.toLowerCase()) ||
          ($('filter').selectedIndex === 1 && !a.enabled) ||
          ($('filter').selectedIndex === 2 && a.enabled)
        )
          return '';
        return (
          '<div class="row item"><button class="symbol" onclick="detail(' +
          i +
          ')" title="查看详情">' +
          icons[a.type] +
          '</button><div class="grow"><button class="link" onclick="detail(' +
          i +
          ')">' +
          esc(a.name) +
          '</button><p><b class="tag">' +
          sourceName(a) +
          '</b>' +
          (hotkeyFailed(a) ? '快捷键注册失败 · ' : blocked(a) ? '服务已停用 · ' : '') +
          labels(a) +
          (a.type === 3 ? ' · ' : ' · ' + a.fields.length + ' 个字段 · ') +
          (a.logs.length ? '最近请求 ' + a.logs[0].time : '暂无调用') +
          '</p></div><label class="switchrow" title="' +
          (a.enabled ? '停用' : '启用') +
          '触发器"><input type="checkbox" role="switch" id="switch-' +
          i +
          '" aria-label="' +
          esc(a.name) +
          '" ' +
          (a.enabled ? 'checked' : '') +
          ' onchange="setEnabled(' +
          i +
          ',this)"></label><button class="row-action" aria-label="编辑" onclick="edit(' +
          i +
          ')">' +
          actionIcons[0] +
          '</button><button class="row-action" aria-label="接入与测试" onclick="detail(' +
          i +
          ')">' +
          actionIcons[1] +
          '</button></div>'
        );
      })
      .join('') ||
    '<p class="empty">' +
      (items.length ? '没有匹配的触发器' : '还没有触发器，创建第一个 HTTP 通知吧。') +
      '</p>';
}
function save() {
  if (!checkSource()) return;
  preview();
  if (!d.name) {
    note('请输入触发器名称');
    return $('name').focus();
  }
  if (items.some((a, i) => i !== d.i && a.name === d.name)) return note('这个名称已经存在');
  let keys = d.fields.map((f) => f[0]);
  if (keys.some((k) => !/^[_a-zA-Z]\w*$/.test(k)) || new Set(keys).size !== keys.length)
    return note('字段名请使用英文、数字或下划线，不能重复或以数字开头');
  for (const [k, v, r, t = 'string', fallback = ''] of d.fields) {
    for (const x of [v, r ? '' : fallback])
      if (
        x.trim() &&
        ((t === 'number' && !Number.isFinite(Number(x))) ||
          (t === 'boolean' && !['true', 'false'].includes(x)))
      )
        return note(k + ' 请填写' + (t === 'number' ? '数字' : 'true 或 false'));
  }
  if (d.fields.some((f) => f[2] && !f[1].trim())) return note('请填写必填字段的示例值');
  if (
    [
      ...[d.body, d.fx.includes(0) ? d.cfg.title : '', d.fx.includes(3) ? d.cfg.line : '']
        .join(' ')
        .matchAll(/\{([^{}]+)\}/g),
    ].some((m) => !keys.includes(m[1]))
  )
    return note('通知内容中有未定义的字段');
  if ((d.fx.includes(0) && !sample().body) || (d.fx.includes(3) && !sample().line))
    return note('请填写通知内容');
  let fresh = d.i < 0;
  if (fresh) {
    d.i = items.length;
    d.id = uuid();
    d.logs = [];
  }
  items[d.i] = d;
  if (!persist()) return;
  detail(d.i);
  if (blocked(d)) return note('已保存，关联服务尚未启用');
  note(fresh ? (d.enabled && !pref.paused ? '已创建 · 等待触发' : '已创建 · 已暂停') : '修改已保存');
}
function payload() {
  return JSON.stringify(examplesForRequest(), null, 2);
}
function detail(i) {
  readLogs();
  start(0);
  d = items[i];
  d.i = i;
  app.innerHTML =
    '<button class="back" onclick="list()">‹ 我的触发器</button><div class="row"><h2>' +
    esc(d.name) +
    '</h2><b class="tag">' +
    sourceName(d) +
    '</b>' +
    status(d) +
    '<button onclick="toggle()">' +
    (d.enabled ? '暂停' : '启用') +
    '</button><button onclick="edit(' +
    i +
    ')">编辑</button></div><p>' +
    labels(d) +
    '　·　' +
    esc(d.body || '无文本') +
    '</p><div id="panel">' +
    (d.type === 3 ? '' : networkDetail()) +
    '<details id="simulate" open><summary>模拟触发</summary>' +
    simulation() +
    '</details><details><summary>调用记录</summary><div id="recent">' +
    records(d.logs) +
    '</div></details><footer><button class="danger" onclick="removeItem()">删除</button><button onclick="duplicate()">复制为新触发器</button></footer></div>';
  if (d.type !== 3) {
    $('input').value = payload();
    configureAddress();
  }
}
function networkDetail() {
  return (
    '<div class="row"><h3 class="grow">调用地址</h3><button onclick="copyText(0)">复制地址</button></div><pre><b class="green">POST</b>  <span id="url">/api/hooks/' +
    d.id +
    '</span></pre><h3>请求字段 · application/json</h3>' +
    (d.fields
      .map(
        ([k, v, r, t = 'string', fallback = '']) =>
          '<div class="row fieldline"><code>' +
          esc(k) +
          '</code><span>' +
          (r ? '必填' : '可选') +
          ' · ' +
          types[t] +
          (!r && fallback ? ' · 默认 ' + esc(fallback) : '') +
          '</span><span class="grow">' +
          esc(v) +
          '</span></div>',
      )
      .join('') || '<p>无入参，发送空对象即可。</p>') +
    '<div class="row"><h3 class="grow">请求示例</h3><button onclick="copyText(1)">复制 cURL</button></div><pre id="json">' +
    esc(payload()) +
    '</pre>'
  );
}
function duplicate() {
  edit(d.i);
  d.i = -1;
  $('name').value += ' 副本';
  app.querySelector('h2').textContent = '复制为新触发器';
  app.querySelector('footer .primary').textContent = '创建触发器';
  preview();
}
function toggle() {
  d.enabled = !d.enabled;
  if (!persist()) return;
  detail(d.i);
}
function removeItem() {
  if (confirm('删除「' + d.name + '」？')) {
    items.splice(d.i, 1);
    if (!persist()) return;
    list();
  }
}
function resetBody() {
  $('input').value = payload();
  $('result').innerHTML = '';
}
function bad() {
  $('input').value = '{"unexpected": true}';
}
const defaults = {
  seconds: 4,
  title: '',
  edge: '#2675ed',
  width: 8,
  edgeTime: 2,
  fill: '#ff763d',
  opacity: 16,
  fillTime: 2,
  ink: '#ffdd59',
  size: 32,
  speed: 6,
  lane: 22,
  line: '',
  tone: 660,
  volume: 20,
};
let active = 0;
function setup(n) {
  active = d.fx.includes(n) ? n : d.fx[0];
  const cfg = d.cfg;
  function range(k, label, min, max, unit) {
    return (
      '<label class="setting">' +
      label +
      '<input type="range" min="' +
      min +
      '" max="' +
      max +
      '" value="' +
      cfg[k] +
      '" oninput="d.cfg.' +
      k +
      '=+this.value;this.nextElementSibling.textContent=this.value+this.dataset.unit" data-unit="' +
      unit +
      '"><output>' +
      cfg[k] +
      unit +
      '</output></label>'
    );
  }
  function color(k, label) {
    return (
      '<label class="setting">' +
      label +
      '<input type="color" value="' +
      cfg[k] +
      '" oninput="d.cfg.' +
      k +
      '=this.value;this.nextElementSibling.textContent=this.value"><code>' +
      cfg[k] +
      '</code></label>'
    );
  }
  function template(k, label, hint) {
    return (
      '<label class="template">' +
      label +
      '<input class="wide" placeholder="' +
      hint +
      '" value="' +
      esc(cfg[k]) +
      '" oninput="d.cfg.' +
      k +
      '=this.value;preview()"></label>'
    );
  }
  const options = [
    template('title', '通知标题', '默认使用触发器名称') + range('seconds', '停留时间', 1, 10, ' 秒'),
    selectRow(
      '边缘样式',
      cfg.edgeStyle,
      {
        sweep: '流光',
        pulse: '呼吸',
        dual: '双流光',
        dash: '虚线',
        corner: '四角',
        rainbow: '彩虹',
      },
      'd.cfg.edgeStyle=this.value',
      'setting',
    ) +
      color('edge', '边缘颜色') +
      range('edgeOpacity', '不透明度', 10, 100, '%') +
      range('width', '线条宽度', 2, 28, ' px') +
      range('edgeTime', '持续时间', 1, 8, ' 秒'),
    color('fill', '闪光颜色') +
      range('opacity', '不透明度', 5, 35, '%') +
      range('fillTime', '持续时间', 1, 6, ' 秒'),
    template('line', '弹幕内容', '默认使用下方通知内容') +
      color('ink', '文字颜色') +
      range('inkOpacity', '不透明度', 10, 100, '%') +
      range('size', '字号', 16, 60, ' px') +
      range('speed', '穿屏时间', 3, 15, ' 秒') +
      range('lane', '距顶部', 10, 85, '%'),
    '<label class="setting">提示音<select onchange="d.cfg.tone=+this.value">' +
      [440, 660, 880]
        .map(
          (v, i) =>
            '<option value="' +
            v +
            '" ' +
            (cfg.tone === v ? 'selected' : '') +
            '>' +
            ['低鸣', '清铃', '高音'][i] +
            '</option>',
        )
        .join('') +
      '</select></label>' +
      range('volume', '音量', 0, 100, '%'),
  ];
  $('config').innerHTML = d.fx
    .map(
      (i) =>
        '<details ' +
        (i === active || page !== 0 ? 'open' : '') +
        '><summary>' +
        effects[i] +
        '</summary>' +
        options[i] +
        '<div class="row"><small>仅预览当前效果</small><button onclick="playSample([' +
        i +
        '])">' +
        (i === 4 ? '试听' : '单独预览') +
        '</button></div></details>',
    )
    .join('');
}
function renderMessage(obj) {
  const fill = (t) => t.replace(/\{([^{}]+)\}/g, (_, k) => (Object.hasOwn(obj, k) ? obj[k] : '')).trim();
  const body = fill(d.body);
  return {
    title: fill(d.cfg.title) || d.name || '未命名触发器',
    body,
    line: d.cfg.line.trim() ? fill(d.cfg.line) : body,
  };
}
function sample() {
  return renderMessage(
    Object.fromEntries(d.fields.map(([k, v, r, , f]) => [k, v.trim() ? v : (!r && f) || ''])),
  );
}
const internal = (a) => a.type === 2 && a.builtin === true;
const hotkeyFailed = (a) => a.type === 3 && a.enabled && runtime.hotkeyErrors?.includes(a.shortcut);
const blocked = (a) =>
  !a.type
    ? pref.httpOn === false
    : a.type === 1
      ? groupFor(a)?.enabled === false
      : internal(a)
        ? !broker.on
        : a.type === 2 && remoteFor(a)?.enabled === false;
const addressFor = (a) =>
  a.type === 1
    ? groupFor(a)?.address || '未配置'
    : internal(a)
      ? localAddress()
      : remoteFor(a)?.address || '未配置';
function localAddress() {
  return 'mqtt://127.0.0.1:' + broker.port;
}
function sourceName(a) {
  if (a.type === 3) return '快捷键 · ' + esc(a.shortcut);
  return a.type === 1
    ? '组播 · ' + esc(groupFor(a)?.name || '未配置')
    : a.type !== 2
      ? sources[a.type]
      : internal(a)
        ? '内置 MQTT'
        : 'MQTT · ' + esc(remoteFor(a)?.name || '未配置');
}
const groupFor = (a) => groups.find((g) => g.id === a.groupId);
const usersOf = (g) => items.filter((a) => a.type === 1 && a.groupId === g.id);
function groupForm(i = -1) {
  const modal = $('connection'),
    g = groups[i],
    refs = g ? usersOf(g) : [];
  modal.innerHTML =
    '<form id="groupForm"><h2 id="serviceTitle">' +
    (g ? '编辑' : '添加') +
    '组播地址</h2>' +
    inputRow('名称', 'groupName', g?.name || '') +
    inputRow('组播地址与端口', 'groupAddr', g?.address || '') +
    inputRow('来源白名单（IPv4 或 CIDR，逗号分隔）', 'groupAllow', g?.rule || '') +
    '<p class="hint">' +
    (refs.length ? '修改将同步应用到 ' + refs.length + ' 个触发器。删除前请先为它们选择其他组播地址。' : '') +
    '</p><div role="alert" id="serviceError" class="danger"></div><div class="row service-actions">' +
    (g
      ? '<button type="button" class="danger" id="removeGroup" ' +
        (refs.length ? 'disabled' : '') +
        '>删除</button>'
      : '') +
    '<button type="button" onclick="this.form.parentElement.close()">取消</button><button class="primary">保存</button></div></form>';
  $('groupName').placeholder = '例如：客厅设备';
  $('groupAddr').placeholder = '239.255.86.42:8643';
  $('groupAllow').placeholder = '192.168.1.0/24';
  if (g)
    $('removeGroup').onclick = () => {
      if (usersOf(g).length || !confirm('删除组播地址「' + g.name + '」？')) return;
      groups.splice(i, 1);
      if (!storePref()) return;
      modal.close();
      refreshServices();
    };
  $('groupForm').onsubmit = (e) => {
    e.preventDefault();
    const name = $('groupName').value.trim(),
      address = $('groupAddr').value.trim(),
      rule = $('groupAllow')
        .value.split(',')
        .map((s) => s.trim())
        .join(',');
    if (!name || groups.some((x) => x !== g && x.name === name)) return note('请输入不重复的组播名称');
    const [ip, port, ...rest] = address.split(':');
    if (
      !validIP(ip) ||
      +ip.split('.')[0] < 224 ||
      +ip.split('.')[0] > 239 ||
      !/^\d+$/.test(port) ||
      +port < 1 ||
      +port > 65535 ||
      rest.length
    )
      return note('请填写有效的 IPv4 组播地址和端口');
    if (!validRules(rule)) return note('请填写有效的来源 IP 或 CIDR');
    if (groups.some((x) => x !== g && x.address === address && x.rule === rule))
      return note('相同的组播地址和白名单已存在，请直接选择');
    const entry = g || { id: uuid(), enabled: true };
    Object.assign(entry, { name, address, rule });
    if (!g) groups.push(entry);
    if (!storePref()) return;
    modal.close();
    if (page === 4) {
      refreshServices();
      if (!g) document.querySelector('#groupPanel .svc:last-child').scrollIntoView({ block: 'nearest' });
    } else {
      d.groupId = entry.id;
      groupChooser();
    }
  };
  modal.showModal();
}
function groupChooser() {
  const g = groupFor(d);
  $('groupInfo').innerHTML =
    '<h3>局域网组播</h3><div class="row">' +
    (groups.length
      ? '<select class="grow" aria-label="选择组播地址" onchange="d.groupId=this.value;groupChooser()">' +
        (g ? '' : '<option value="">请选择组播地址</option>') +
        groups
          .map(
            (x) =>
              '<option value="' + x.id + '" ' + (x === g ? 'selected' : '') + '>' + esc(x.name) + '</option>',
          )
          .join('') +
        '</select>'
      : '<span class="grow">尚未配置组播地址</span>') +
    '<button onclick="groupForm()">＋ 添加组播地址</button></div>' +
    (g ? '<p class="hint">' + esc(g.address) + '　·　来源白名单：' + esc(g.rule) + '</p>' : '');
}
const remoteFor = (a) => remotes.find((r) => r.id === a.remoteId);
const linked = (r) => items.filter((a) => a.type === 2 && !internal(a) && a.remoteId === r.id);
function remoteForm(i = -1) {
  const modal = $('connection'),
    r = remotes[i],
    refs = r ? linked(r) : [];
  modal.innerHTML =
    '<form id="remoteForm"><h2 id="serviceTitle">' +
    (r ? '编辑' : '添加') +
    '外部 MQTT 服务器</h2>' +
    inputRow('服务器名称', 'remoteName', r?.name || '') +
    inputRow('Broker 地址', 'remoteAddress', r?.address || '') +
    '<p class="hint">' +
    (refs.length
      ? '修改将同步应用到 ' + refs.length + ' 个触发器。删除前请先切换这些触发器的服务器。'
      : '地址支持 mqtt:// 或 mqtts://') +
    '</p><div role="alert" id="serviceError" class="danger"></div><div class="row service-actions">' +
    (r
      ? '<button type="button" class="danger" id="removeRemote" ' +
        (refs.length ? 'disabled' : '') +
        '>删除</button>'
      : '') +
    '<button type="button" onclick="this.form.parentElement.close()">取消</button><button class="primary">保存</button></div></form>';
  $('remoteName').placeholder = '例如：办公室';
  $('remoteAddress').placeholder = 'mqtt://broker.local:1883';
  if (r)
    $('removeRemote').onclick = () => {
      if (linked(r).length || !confirm('删除服务器「' + r.name + '」？')) return;
      remotes.splice(i, 1);
      if (!storePref()) return;
      modal.close();
      refreshServices();
    };
  $('remoteForm').onsubmit = (e) => {
    e.preventDefault();
    const name = $('remoteName').value.trim(),
      address = $('remoteAddress').value.trim();
    if (!name || remotes.some((x) => x !== r && x.name === name)) return note('请输入不重复的服务器名称');
    const match = address.match(/^mqtts?:\/\/[\w.-]+(?::(\d+))?$/);
    if (!match || (match[1] && (+match[1] < 1 || +match[1] > 65535)))
      return note('请检查地址，例如 mqtt://broker.local:1883');
    if (remotes.some((x) => x !== r && x.address === address)) return note('该地址已添加，请选择已有服务器');
    const entry = r || { id: uuid(), enabled: true };
    Object.assign(entry, {
      name,
      address: match[1] ? address : address + (address.startsWith('mqtts:') ? ':8883' : ':1883'),
    });
    if (!r) remotes.push(entry);
    if (!storePref()) return;
    modal.close();
    if (page === 4) {
      refreshServices();
      if (!r) document.querySelector('#remotePanel .svc:last-child').scrollIntoView({ block: 'nearest' });
    } else {
      d.remoteId = entry.id;
      showBroker();
    }
  };
  modal.showModal();
}
function remoteChooser() {
  if (!d.remoteId && remotes.length) d.remoteId = remotes[0].id;
  $('remoteInfo').innerHTML =
    '<div class="row broker-actions">' +
    (remotes.length
      ? '<select class="grow" aria-label="选择外部服务器" onchange="d.remoteId=this.value;showBroker()">' +
        (remoteFor(d) ? '' : '<option value="">请选择服务器</option>') +
        remotes
          .map(
            (r) =>
              '<option value="' +
              r.id +
              '" ' +
              (r.id === d.remoteId ? 'selected' : '') +
              '>' +
              esc(r.name) +
              '</option>',
          )
          .join('') +
        '</select>'
      : '<span class="grow">尚未配置外部服务器</span>') +
    '<button onclick="remoteForm()">＋ 添加服务器</button></div>' +
    (remoteFor(d) ? '<p class="hint">' + esc(remoteFor(d).address) + '</p>' : '');
}
function refreshServices() {
  const y = app.scrollTop,
    open = new Set([...app.querySelectorAll('.svc details[open]')].map((el) => el.id));
  services();
  for (const el of app.querySelectorAll('.svc details')) el.open = open.has(el.id);
  app.scrollTop = y;
}
function toggleBroker() {
  broker.on = !broker.on;
  if (!storePref()) return;
  if (page === 4) refreshServices();
  else if ($('mqttSource')) showBroker();
  else detail(d.i);
}
function configureBroker() {
  const modal = $('connection');
  modal.innerHTML =
    '<form id="localForm"><h2 id="serviceTitle">内置 MQTT 服务器</h2><label class="template">监听范围<select class="wide" id="scope"><option>仅本机 · 127.0.0.1</option><option>局域网 · 0.0.0.0</option></select></label>' +
    inputRow('监听端口', 'brokerPort', broker.port) +
    switchRow('用户名和密码认证', broker.auth, 'credentials()') +
    '<div id="credentials"></div><div class="danger" role="alert" id="serviceError"></div><div class="row service-actions"><button type="button" onclick="this.form.parentElement.close()">取消</button><button class="primary">保存</button></div></form>';
  $('scope').selectedIndex = Number(broker.lan);
  $('scope').onchange = credentials;
  credentials();
  $('localForm').onsubmit = (e) => {
    e.preventDefault();
    const raw = $('brokerPort').value.trim(),
      port = Number(raw);
    if (!/^\d+$/.test(raw) || port < 1 || port > 65535) return note('端口范围为 1 到 65535');
    if (port === Number(pref.host.split(':')[1])) return note('该端口已分配给 HTTP 服务');
    Object.assign(broker, {
      port,
      lan: !!$('scope').selectedIndex,
      auth: $('localForm').querySelector('input[type=checkbox]').checked,
    });
    if (broker.auth) {
      broker.user = $('brokerUser').value.trim();
      broker.password = $('brokerPassword').value || broker.password || '';
    } else {
      delete broker.user;
      delete broker.password;
    }
    if (!storePref()) return;
    modal.close();
    refreshServices();
    note('内置 MQTT 配置已保存');
  };
  modal.showModal();
}
function credentials() {
  const auth = $('localForm').querySelector('input[type=checkbox]');
  auth.disabled = !!$('scope').selectedIndex;
  if (auth.disabled) auth.checked = true;
  $('credentials').innerHTML =
    (auth.disabled ? '<p>局域网模式需要认证，MQTT 连接未加密。</p>' : '') +
    (auth.checked
      ? inputRow('用户名', 'brokerUser', broker.user || '') +
        '<label class="template">密码<input id="brokerPassword" type="password" autocomplete="new-password" placeholder="' +
        (broker.password ? '留空保留原密码' : '至少 8 字节') +
        '"></label>'
      : '');
}
function mqttSource() {
  return (
    '<div id="mqttSource"><h3>MQTT 服务器</h3><div class="broker-choice"><button type="button" onclick="chooseBroker(true)">内置服务器</button><button type="button" onclick="chooseBroker(false)">外部服务器</button></div><div id="localInfo"></div><div id="remoteInfo"></div><dialog id="connection" aria-labelledby="serviceTitle"></dialog>' +
    inputRow('订阅主题', 'rule', d.rule) +
    '</div>'
  );
}
function chooseBroker(builtin) {
  d.builtin = builtin;
  showBroker();
}
function showBroker() {
  const local = internal(d);
  document
    .querySelectorAll('.broker-choice button')
    .forEach((b, i) => b.setAttribute('aria-pressed', String(local === !i)));
  $('remoteInfo').hidden = local;
  if (!local) remoteChooser();
  $('localInfo').innerHTML = local
    ? '<div class="row broker-info"><div class="grow"><strong>' +
      localAddress() +
      '</strong><p>' +
      (broker.on ? '运行中' : '已关闭，启用后才能收到消息') +
      (broker.auth ? ' · 已开启认证' : '') +
      '</p></div>' +
      (broker.on ? '' : '<button type="button" onclick="toggleBroker()">启用内置服务器</button>') +
      '</div>'
    : '';
}
function theme() {
  document.body.classList.toggle(
    'dark',
    pref.theme === '深色' || (pref.theme === '自动' && matchMedia('(prefers-color-scheme: dark)').matches),
  );
}
let page = 0;
matchMedia('(prefers-color-scheme: dark)').addEventListener('change', theme);
function cycleTheme() {
  pref.theme = themeModes[(themeModes.indexOf(pref.theme) + 1) % 3];
  if (!storePref()) return;
  $('themeButton').focus({ preventScroll: true });
}
function nav() {
  $('nav').innerHTML = ['触发器', '请求日志', '通用设置', '服务设置']
    .map((v, i) => {
      let k = [0, 1, 2, 4][i];
      return (
        '<button aria-label="' +
        v +
        '" title="' +
        v +
        '" class="' +
        (page === k ? 'current' : '') +
        '" onclick="go(' +
        k +
        ')"><span aria-hidden="true">' +
        menuIcons[i] +
        '</span><b>' +
        v +
        '</b></button>'
      );
    })
    .join('');
  const idx = themeModes.indexOf(pref.theme),
    names = ['跟随系统', '浅色', '深色'];
  const tip = '外观：' + names[idx] + '，点击切换到' + names[(idx + 1) % 3];
  $('state').innerHTML =
    '<button id="themeButton" class="theme-toggle" title="' +
    tip +
    '" aria-label="' +
    tip +
    '" onclick="cycleTheme()">' +
    themeIcons[idx] +
    '</button>';
}
function go(i) {
  [list, historyView, general, null, services][i]();
}
function start(i) {
  page = i;
  nav();
  app.scrollTop = 0;
  window.scrollTo(0, 0);
}
function pauseAll() {
  pref.paused = !pref.paused;
  if (!storePref()) return;
  go(0);
}
function mute() {
  pref.muted = !pref.muted;
  if (!storePref()) return;
  note(pref.muted ? '已静音' : '声音已恢复');
  if (page === 2) general();
}
function list() {
  start(0);
  readLogs();
  app.innerHTML =
    '<div class="row"><h2>触发器</h2><button class="row-action global-pause" aria-label="' +
    (pref.paused ? '恢复全部' : '全局暂停') +
    '" onclick="pauseAll()">' +
    pauseIcons[Number(pref.paused)] +
    '</button><button class="primary row-action new-trigger" aria-label="新建触发器" onclick="pick()">' +
    addIcon +
    '</button></div><p id="counts" aria-live="polite"></p><div class="row tools"><input id="search" placeholder="搜索触发器" oninput="rows()"><select id="sourceFilter" onchange="rows()"><option>全部来源</option>' +
    sources.map((s) => '<option>' + s + '</option>').join('') +
    '</select><select id="filter" onchange="rows()"><option>全部状态</option><option>已启用</option><option>已停用</option></select></div><div id="rows"></div>';
  rows();
}
function pick() {
  start(0);
  app.innerHTML =
    '<button class="back" onclick="list()">‹ 我的触发器</button><h2>新建触发器</h2><h3>选择触发来源</h3>' +
    sources
      .map(
        (s, i) =>
          '<button class="pick row" onclick="edit(-1,' +
          i +
          ')"><span class="symbol">' +
          icons[i] +
          '</span><div class="grow"><strong>' +
          s +
          '</strong><p>' +
          [
            '外部应用通过专属地址发送 POST 请求',
            '接收局域网设备发到指定组播地址的 UDP 消息',
            '使用内置或外部 MQTT 服务器，订阅消息主题',
            '在任意应用中按下全局快捷键，触发本机通知',
          ][i] +
          '</p></div>›</button>',
      )
      .join('');
}
function inputRow(label, id, v) {
  return (
    '<label class="template">' + label + '<input class="wide" id="' + id + '" value="' + esc(v) + '"></label>'
  );
}
function shortcutEditor() {
  $('params').hidden = true;
  $('body').previousElementSibling.querySelector('small').hidden = true;
  const modifiers = ['⌃', '⌥', '⇧', '⌘'];
  const keys = [...'ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789'];
  $('name').insertAdjacentHTML(
    'afterend',
    '<h3>全局快捷键</h3><div class="row" id="shortcut">' +
      ['Control', 'Option', 'Shift', 'Command']
        .map(
          (label, i) =>
            '<label><input type="checkbox" value="' +
            modifiers[i] +
            '" ' +
            (d.shortcut.includes(modifiers[i]) ? 'checked' : '') +
            '>' +
            modifiers[i] +
            ' ' +
            label +
            '</label>',
        )
        .join('') +
      '<select aria-label="主键">' +
      keys.map((k) => '<option>' + k + '</option>').join('') +
      '</select><strong id="combo"></strong></div>',
  );
  const row = $('shortcut'),
    key = row.querySelector('select');
  key.value = d.shortcut.slice(-1);
  row.onchange = () => {
    d.shortcut = [...row.querySelectorAll('input:checked')].map((el) => el.value).join('') + key.value;
    $('combo').textContent = d.shortcut;
  };
  row.onchange();
}
function edit(i = -1, t = 0, builtin = true, remoteIndex = -1) {
  start(0);
  editor(i);
  if (i < 0) {
    d.type = t;
    if (t === 3) {
      d.shortcut = '⌥⌘N';
      d.fields = [];
      $('body').value = '休息一下';
    } else if (t === 1) {
      d.fields = [
        ['user', '小林', true],
        ['text', '晚上好！', true],
      ];
      $('body').value = '{user}：{text}';
    } else if (t === 2) {
      d.rule = 'snotice/events';
      d.fields = [
        ['host', 'web-01', true],
        ['cpu', '95', true],
      ];
      $('body').value = '{host} CPU 占用 {cpu}%';
    }
    draw();
  }
  app.querySelector('h2').textContent = (i < 0 ? '新建' : '编辑') + ' ' + sources[d.type] + ' 触发器';
  if (d.type === 3) {
    shortcutEditor();
  } else if (d.type === 2) {
    if (i < 0) {
      d.builtin = builtin;
      d.remoteId = remotes[remoteIndex]?.id;
    }
    $('name').insertAdjacentHTML('afterend', mqttSource());
    showBroker();
  } else if (d.type === 1) {
    if (i < 0) d.groupId = groups[remoteIndex]?.id || groups[0]?.id;
    $('name').insertAdjacentHTML(
      'afterend',
      '<div id="groupInfo"></div><dialog id="connection" aria-labelledby="serviceTitle"></dialog>',
    );
    groupChooser();
  } else
    $('name').insertAdjacentHTML(
      'afterend',
      '<p>POST · ' + esc(pref.host) + '/api/hooks/' + (i < 0 ? '创建后分配' : d.id) + '</p>',
    );
}
function validIP(s) {
  return /^(\d{1,3}\.){3}\d{1,3}$/.test(s) && s.split('.').every((n) => +n < 256);
}
function validRules(rules) {
  return rules.split(',').every((s) => {
    let [ip, p, ...rest] = s.trim().split('/');
    return !rest.length && validIP(ip) && (p === undefined || (/^\d+$/.test(p) && +p <= 32));
  });
}
function checkSource() {
  delete d.address;
  if (d.type !== 2) delete d.rule;
  if (!d.type) return true;
  if (d.type === 3) {
    if (!/[⌃⌥⌘]/.test(d.shortcut)) return note('请至少选择 Control、Option 或 Command');
    return true;
  }
  if (d.type === 1) {
    if (!groupFor(d)) return note('请选择或添加组播地址');
    return true;
  }
  d.rule = $('rule').value.trim();
  if (internal(d)) delete d.remoteId;
  else if (!remoteFor(d)) return note('请选择或添加外部 MQTT 服务器');
  if (
    !d.rule ||
    d.rule.split('/').some((s, i, a) => /[+#]/.test(s) && s !== '+' && !(s === '#' && i === a.length - 1))
  )
    return note('请检查订阅主题');
  return true;
}
function simulation() {
  if (d.type === 3) {
    return '<button class="primary" onclick="fire()">模拟按下快捷键</button><div id="result"></div>';
  }
  const origin =
    d.type === 1
      ? inputRow('发送方 IPv4 地址', 'origin', (groupFor(d)?.rule || '').split(/[,/]/)[0])
      : d.type === 2
        ? inputRow('发布主题', 'origin', d.rule.replaceAll('+', 'device').replace('#', 'event'))
        : '';
  return (
    origin +
    '<div class="row"><h3 class="grow">' +
    ['POST 请求体', 'UDP 数据报', 'MQTT 消息体'][d.type] +
    ' · JSON</h3><button onclick="bad()">错误示例</button><button onclick="resetBody()">恢复示例</button></div><textarea spellcheck="false" id="input"></textarea><div class="row"><button class="primary" onclick="fire()">' +
    ['模拟 POST', '模拟接收组播', '模拟发布消息'][d.type] +
    '</button><small>通过本机通知通道测试</small></div><div id="result"></div>'
  );
}
function configureAddress() {
  const panel = $('panel');
  const udp = d.type === 1;
  if (!d.type) {
    const host = pref.host.replace(/^0\.0\.0\.0:/, '127.0.0.1:').replace(/^\[::\]:/, '[::1]:');
    $('url').textContent = 'http://' + host + '/api/hooks/' + d.id;
    return;
  }
  panel.querySelector('h3').textContent = udp
    ? '组播地址'
    : internal(d)
      ? '内置服务器 · 本机地址'
      : '外部 Broker 地址';
  panel.querySelector('pre').innerHTML = '<span id="url">' + esc(addressFor(d)) + '</span>';
  panel
    .querySelector('pre')
    .insertAdjacentHTML(
      'afterend',
      '<h3>' +
        (udp ? '允许的来源' : '订阅主题') +
        '</h3><pre>' +
        esc(udp ? groupFor(d)?.rule || '未配置' : d.rule) +
        '</pre>',
    );
  panel.querySelectorAll('h3')[2].textContent = '消息字段 · JSON';
  panel.querySelector('[onclick="copyText(1)"]').textContent = '复制消息体';
  if (internal(d))
    $('url').parentElement.insertAdjacentHTML(
      'afterend',
      (broker.lan ? '<p>局域网设备请使用这台 Mac 的局域网 IP，端口 ' + broker.port + '。</p>' : '') +
        (broker.auth ? '<p>已开启用户名和密码认证</p>' : '') +
        (broker.on ? '' : '<button onclick="toggleBroker()">启用内置服务器</button>'),
    );
}
function records(logs) {
  return (
    logs
      .map(
        (l) =>
          '<details><summary><b class="' +
          (l.code >= 200 && l.code < 300 ? 'green' : 'danger') +
          '">' +
          (l.code >= 200 && l.code < 300 ? '成功' : '失败') +
          '</b>　' +
          esc(l.source || 'HTTP') +
          ' · ' +
          esc(l.name) +
          '　<small>' +
          esc(l.time) +
          '</small></summary><p>' +
          esc(l.msg) +
          '</p><pre>' +
          esc(l.raw) +
          '</pre>' +
          esc(l.value || '') +
          '</details>',
      )
      .join('') || '<p class="empty">暂无调用记录</p>'
  );
}
function historyView() {
  start(1);
  readLogs();
  app.innerHTML =
    '<div class="row"><h2>请求日志</h2><button class="row-action clear-logs" aria-label="清空记录" onclick="clearLogs()">' +
    trashIcon +
    '</button></div><div class="row tools"><select id="logType" onchange="logs()"><option>全部来源</option>' +
    sources.map((s) => '<option>' + s + '</option>').join('') +
    '</select><select id="logStatus" onchange="logs()"><option>全部结果</option><option>成功</option><option>失败</option></select></div><div id="logList"></div>';
  logs();
}
function logs() {
  $('logList').innerHTML = records(
    allLogs
      .filter(
        (l) =>
          (!$('logType').selectedIndex || $('logType').value === l.source) &&
          (!$('logStatus').selectedIndex ||
            $('logStatus').selectedIndex === (l.code >= 200 && l.code < 300 ? 1 : 2)),
      )
      .sort((a, b) => b.stamp - a.stamp),
  );
}
function clearLogs() {
  if (confirm('清空所有调用记录？')) {
    call('logs', true);
    readLogs();
    logs();
  }
}
function switchRow(label, checked, action) {
  return (
    '<label class="switchrow">' +
    label +
    '<input type="checkbox" ' +
    (checked ? 'checked' : '') +
    ' onchange="' +
    action +
    '"></label>'
  );
}
function selectRow(label, value, choices, action, style = 'switchrow') {
  return (
    '<label class="' +
    style +
    '">' +
    label +
    '<select onchange="' +
    action +
    '">' +
    Object.entries(choices)
      .map(
        ([key, text]) =>
          '<option value="' +
          key +
          '"' +
          (String(value) === key ? ' selected' : '') +
          '>' +
          text +
          '</option>',
      )
      .join('') +
    '</select></label>'
  );
}
function general() {
  start(2);
  app.innerHTML =
    '<h2>通用设置</h2><h3>应用</h3><div class="prefs-group">' +
    switchRow('登录时启动', pref.login, 'pref.login=this.checked;storePref()') +
    switchRow('暂停接收所有触发', pref.paused, 'pref.paused=this.checked;storePref()') +
    '</div><h3>通知通道</h3><div class="prefs-group">' +
    switchRow('闪屏', pref.showFlash, 'pref.showFlash=this.checked;storePref()') +
    switchRow('弹幕', pref.showBarrage, 'pref.showBarrage=this.checked;storePref()') +
    switchRow('声音', !pref.muted, 'mute()') +
    '</div><h3>屏幕与预览</h3><div class="prefs-group">' +
    selectRow(
      '闪屏与弹幕显示位置',
      pref.display,
      { primary: '主屏幕', cursor: '鼠标所在屏幕', all: '所有屏幕' },
      'pref.display=this.value;storePref()',
    ) +
    selectRow(
      '菜单栏预览时长',
      pref.previewSeconds,
      { 2: '2 秒', 4: '4 秒', 8: '8 秒' },
      'pref.previewSeconds=+this.value;storePref()',
    ) +
    '</div>';
}
function setService(input) {
  const id = input.closest('.svc').querySelector('details').id.slice(4);
  if (id === 'broker') toggleBroker();
  else {
    if (id === 'http') pref.httpOn = input.checked;
    else [...groups, ...remotes].find((r) => r.id === id).enabled = input.checked;
    if (!storePref()) return;
  }
}
function serviceRow(id, type, name, address, refs, configure, create, info = '', enabled = true, extra = '') {
  const names = refs.map((a) => esc(a.name)).join('、') || '暂无';
  const label = esc(name);
  const control =
    '<label class="switchrow"><input aria-label="启用' +
    label +
    '" role="switch" type="checkbox" ' +
    (enabled ? 'checked' : '') +
    ' onchange="setService(this)"></label>';
  return (
    '<div class="svc"><details id="svc-' +
    id +
    '"><summary><span class="symbol">' +
    icons[type] +
    '</span><span class="svc-label"><strong>' +
    label +
    '</strong><code>' +
    esc(address) +
    '</code></span><span class="svc-count">' +
    refs.length +
    ' 个触发器</span></summary><div class="svc-more">' +
    info +
    '<p><span>状态</span>' +
    esc(
      !enabled
        ? '已关闭'
        : id === 'http'
          ? '运行中'
          : runtime[id === 'broker' ? 'builtin' : id] || '等待触发器',
    ) +
    '</p><p><span>关联触发器</span>' +
    names +
    '</p><div class="row"><button onclick="' +
    create +
    '">＋ 新建触发器</button>' +
    extra +
    '</div></div></details><div class="svc-tools">' +
    control +
    '<button class="row-action" aria-label="编辑' +
    label +
    '" onclick="' +
    configure +
    '">' +
    actionIcons[0] +
    '</button></div></div>'
  );
}
function sharedPanel(udp, firstRow = '') {
  const data = udp ? groups : remotes,
    key = udp ? 'group' : 'remote',
    title = udp ? '局域网组播' : 'MQTT 服务';
  return (
    '<div id="' +
    key +
    'Panel" class="svc-section"><div class="service-title row"><h3 class="grow">' +
    title +
    '</h3><button class="row-action" aria-label="' +
    (udp ? '添加组播地址' : '添加外部服务器') +
    '" onclick="' +
    key +
    'Form()">' +
    addIcon +
    '</button></div>' +
    firstRow +
    (data
      .map((r, i) =>
        serviceRow(
          r.id,
          udp ? 1 : 2,
          udp ? r.name : '外部 · ' + r.name,
          r.address,
          udp ? usersOf(r) : linked(r),
          key + 'Form(' + i + ')',
          'edit(-1,' + (udp ? 1 : 2) + ',false,' + i + ')',
          udp ? '<p><span>来源白名单</span>' + esc(r.rule) + '</p>' : '',
          r.enabled,
        ),
      )
      .join('') || (udp ? '<p class="hint">暂无组播地址</p>' : '')) +
    '</div>'
  );
}
function services() {
  start(4);
  runtime = call('triggers');
  const mqttInfo =
    '<p><span>监听范围</span>' +
    (broker.lan ? '局域网' : '仅本机') +
    '</p><p><span>身份认证</span>' +
    (broker.auth ? '用户名和密码' : '无需认证') +
    '</p><p><span>连接设备</span>' +
    (runtime.clients || 0) +
    ' 台</p>';
  app.innerHTML =
    '<div class="row"><h2>服务设置</h2></div><div class="svc-section"><h3>HTTP 服务</h3>' +
    serviceRow(
      'http',
      0,
      '本机 HTTP 服务器',
      pref.host,
      items.filter((a) => !a.type),
      'connection()',
      'edit(-1,0)',
      '<p><span>来源白名单</span>' + esc(pref.allow) + '</p>',
      pref.httpOn,
    ) +
    '</div>' +
    sharedPanel(true) +
    sharedPanel(
      false,
      serviceRow(
        'broker',
        2,
        '内置服务器',
        (broker.lan ? '0.0.0.0' : '127.0.0.1') + ':' + broker.port,
        items.filter(internal),
        'configureBroker()',
        'edit(-1,2)',
        mqttInfo,
        broker.on,
      ),
    ) +
    '<dialog id="connection" aria-labelledby="serviceTitle"></dialog>';
}
function connection() {
  const modal = $('connection');
  modal.innerHTML =
    '<form id="connectionForm"><h2 id="serviceTitle">HTTP 设置</h2><p>修改后，所有 HTTP 触发器都将使用新配置。</p>' +
    inputRow('监听地址与端口', 'host', pref.host) +
    inputRow('允许访问的 IP / CIDR', 'allow', pref.allow) +
    '<div class="danger" id="serviceError" role="alert"></div><div class="row service-actions"><button type="button" onclick="this.form.parentElement.close()">取消</button><button class="primary">保存</button></div></form>';
  $('connectionForm').onsubmit = (e) => {
    e.preventDefault();
    if (!saveService()) return;
    modal.close();
    refreshServices();
    note('HTTP 设置已保存');
  };
  modal.showModal();
}
function saveService() {
  let host = $('host').value.trim(),
    allow = $('allow').value.trim(),
    [ip, port, ...rest] = host.split(':');
  if (
    !validIP(ip) ||
    !/^\d+$/.test(port) ||
    +port < 1 ||
    +port > 65535 ||
    rest.length ||
    !allow.split(',').every((r) => r.trim() === '::1' || validRules(r))
  )
    return note('请检查 IPv4 地址、端口和白名单');
  if (Number(port) === broker.port) return note('该端口已分配给内置 MQTT 服务器');
  Object.assign(pref, { host, allow });
  if (!storePref()) return;
  return true;
}
reloadWorkspace(__INITIAL_PAGE__);
setInterval(updateLogs, 3000);
