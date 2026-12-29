// The panel. It knows nothing about networks or keyboards: it draws the state it
// is given and reports what was clicked. In the app that state comes from the
// Rust engine; in the preview, from preview.js.
//
//   const panel = mountPanel(element, send)
//   panel.update(state)
//
// state: os 'mac' | 'windows', theme 'light' | 'dark', me, peer,
//        link 'nearby'     never connected to anything yet
//             'confirm'    clicked Connect here; do both show the same number?
//             'asking'     done here, waiting for the other computer
//             'asked'      the other computer wants to connect to this one
//             'waiting'    knows its peer, cannot reach it right now
//             'connected',
//        nearby [{ id, name, os }], number (shown on both while pairing),
//        asking (this computer asked to pair, so the other one's button is "Allow"),
//        problem (why waiting will not help), error (why connecting failed),
//        known (name of the paired computer, whatever link says),
//        dials (this computer can connect to an address), address (its own),
//        controlling, controlled, capturing, missing (name of a macOS permission),
//        fresh (just paired, not used yet),
//        hotkey, swap, pointer, scroll, login, version (of this app),
//        update { step 'idle' | 'looking' | 'none' (nothing newer) | 'found' (version,
//               installs: false opens the download page) | 'getting' | 'failed' (why) | 'done' }
// send(action, value): switch, connect id, connect-address text, allow, refuse,
//        cancel, forget, permission, set {name: value}, settings-file, log, quit, close,
//        update (look for a newer version, or install the one found),
//        browse true/false (the list of computers is on screen or not)

const SPEEDS = [['Slowest', 0.5], ['Slower', 0.75], ['Normal', 1], ['Faster', 1.5], ['Fastest', 2]]
/// How tall the picture on top is, for each of its shapes.
const TALL = { home: 196, pair: 156, near: 132, strip: 52 }

function mountPanel(root, send) {
  const row = (id, words = '', sign = '') => `<button type="button" class="row" data-id="${id}"><span data-id="${id}-text">${words}</span>${sign && icon(sign)}</button>`
  const push = (id, words = '', more = '') => `<button type="button" class="push ${more}" data-id="${id}">${words}</button>`
  const toggle = id => `<label class="row"><span data-id="${id}-text"></span><input type="checkbox" role="switch" data-id="${id}"></label>`
  const gear = '<button type="button" class="round" data-do="settings" title="Settings" aria-label="Settings">' + icon('settings') + '</button>'
  const half = side => `<button type="button" class="half" data-side="${side}" data-id="${side}"><span class="plane" data-id="${side}-plane">${['night', 'day'].map(c => `<i class="${c}">${'<b></b>'.repeat(4)}</i>`).join('')}</span><span class="word" data-id="${side}-word"></span></button>`
  const arrow = id => `<span class="arrow" data-id="${id}" aria-hidden="true"><i data-id="${id}-pointer"></i><em data-id="${id}-tag"></em></span>`
  const speed = (name, words) => `<label class="speed"><span>${words}</span><input type="range" min="0" max="4" step="1" data-id="${name}" aria-label="${words}"><output data-id="${name}-text"></output></label>`
  const notice = id => `<p class="notice" data-id="${id}" role="alert">${icon('warning')}<span></span></p>`

  root.classList.add('panel')
  root.innerHTML = `
    <div class="stage" data-id="stage">
      ${half('left')}${half('right')}${arrow('theirs')}${arrow('mine')}
      <output class="number" data-id="number"><span data-id="number-left"></span> <span data-id="number-right"></span></output>
      <header class="strip" data-id="strip"><button type="button" class="back" data-id="back" aria-label="Back">${icon('back')}</button><h2 data-id="title"></h2></header>
    </div>
    <div class="view home">
      <div class="foot"><span><b data-id="status"></b><small data-id="detail"></small></span>${gear}</div>
      ${notice('problem')}
    </div>
    <div class="view permission">
      <h2 data-id="permission-title"></h2>
      <p class="hint" data-id="permission-text"></p>
      <div class="group" data-id="permission-list"><span data-id="permission-name"></span></div>
      <div class="foot">${push('permission', 'Open System Settings', 'primary')}${gear}</div>
    </div>
    <div class="view nearby">
      <div class="group found" data-id="found"></div>
      <p class="searching" data-id="searching">${icon('busy')}Open Abrakeydabra on your other computer</p>
      ${notice('error')}
      <div class="foot"><button type="button" class="link" data-id="by-address"></button>${gear}</div>
    </div>
    <div class="view asking">
      <h2 data-id="ask-title"></h2>
      <p class="hint" data-id="ask-text"></p>
      <div class="actions">${push('no')}${push('yes', '', 'primary')}</div>
    </div>
    <form class="view address">
      <p class="hint" data-id="address-text"></p>
      <output data-id="my-address"></output>
      <input class="field" data-id="address" aria-label="Address of the Mac" placeholder="192.168.1.20" autocomplete="off" spellcheck="false" autocapitalize="off">
      ${notice('address-error')}
      <div class="actions" data-id="address-actions"><button type="submit" class="push primary" data-id="address-go">Connect</button></div>
    </form>
    <div class="view settings">
      <h3 data-id="group"></h3>
      <div class="group">${speed('pointer', 'Pointer Speed')}${speed('scroll', 'Scroll Speed')}${toggle('swap')}</div>
      <div class="group">${toggle('login')}${row('other', 'Connect Another Computer', 'next')}${row('forget')}</div>
      <div class="group"><button type="button" class="row" data-id="update"><span data-id="update-text"></span><output data-id="version"></output>${icon('busy')}</button></div>
      ${notice('update-error')}
      <div class="group">${row('file', 'Settings File', 'open')}${row('log', 'Log', 'open')}${row('privacy', 'Privacy', 'open')}${row('quit', 'Quit Abrakeydabra')}</div>
    </div>`

  const el = {}
  root.querySelectorAll('[data-id]').forEach(e => (el[e.dataset.id] = e))
  const text = (id, value) => { if (el[id].textContent !== value) el[id].textContent = value }
  const calm = matchMedia('(prefers-reduced-motion: reduce)')
  /// New words for old ones fade in, so that a change is seen but not jumpy.
  const reword = (id, value) => {
    if (el[id].textContent === value) return
    if (el[id].textContent && !calm.matches) el[id].animate([{ opacity: 0 }, { opacity: 1 }], { duration: 260, easing: 'ease-out' })
    el[id].textContent = value
  }
  const warn = (id, words) => { el[id].hidden = !words; el[id].querySelector('span').textContent = words || '' }

  let state = {}
  let drawnView = '', height = 0
  let view = 'home' // what the user opened: home, nearby, address or settings
  let drawnFound = '', browsing = false, question = '', forgetting = false

  function go(next) {
    view = next
    forgetting = false
    draw()
    if (next === 'address' && state.dials) el.address.focus({ preventScroll: true })
  }

  function draw() {
    const s = state
    const mac = s.os === 'mac'
    const here = mac ? 'this Mac' : 'this PC'
    const peer = short(s.peer || '')
    const live = s.link === 'connected'
    const pairing = isPairing(s.link)
    const showing = pairing ? 'asking' : !s.capturing && view !== 'settings' ? 'permission' : s.link === 'nearby' && view === 'home' ? 'nearby' : view

    Object.assign(root.dataset, { os: s.os, theme: s.theme })
    if (drawnView !== showing) {
      const deep = v => ['home', 'nearby', 'settings', 'address'].indexOf(v)
      root.dataset.way = deep(showing) < 0 || deep(drawnView) < 0 ? 'up' : deep(showing) > deep(drawnView) ? 'in' : 'back'
      drawnView = showing
    }
    for (const e of root.querySelectorAll('.view')) e.hidden = !e.classList.contains(showing)
    if (browsing !== (showing === 'nearby' || showing === 'address')) {
      browsing = !browsing
      send('browse', browsing)
    }

    const keys = hotkeyText(s.hotkey, mac)
    reword('status', !live ? peer : s.controlling ? `Controlling ${peer}` : s.controlled ? `Controlled by ${peer}` : peer)
    reword('detail', !live ? (s.problem ? 'Can’t connect' : 'Not found on this network') : `${keys} to ${s.controlling ? 'come back' : 'switch'}`)
    warn('problem', s.link === 'waiting' && s.problem)
    drawStage(showing, live)

    text('permission-title', mac ? 'Permission needed' : 'Starting')
    text('permission-text', mac ? 'To share this keyboard and pointer, turn on Abrakeydabra under:' : 'Connecting to the keyboard and mouse.')
    text('permission-name', s.missing || 'Accessibility') // or Input Monitoring, when it is switched off
    el['permission-list'].hidden = el.permission.parentNode.hidden = !mac

    const found = s.nearby || []
    const key = JSON.stringify(found)
    if (drawnFound !== key) {
      drawnFound = key
      el.found.replaceChildren(...found.map(device))
    }
    el.searching.hidden = found.length > 0
    warn('error', s.error)
    text('by-address', s.dials ? 'Enter an Address' : 'Show This Mac’s Address')

    if (question !== s.link) {
      question = s.link
      // The panel may open by itself for this, so a click or key meant for
      // something else must not land on "Allow".
      el.yes.disabled = true
      setTimeout(() => { el.yes.disabled = false }, 700)
    }
    if (pairing) {
      const [title, body, warning, no, yes] = {
        asked: [`Allow ${peer} to connect?`, 'Only if it shows this number too.', `It will be able to control ${here}.`, 'Don’t Allow', 'Allow'],
        confirm: [`Is this number on ${peer}?`, 'Look at its screen and compare.', 'If not, another computer may be posing as it.', 'Cancel', 'It Matches'],
        asking: [s.number ? `Waiting for ${peer}` : `Calling ${peer}`, s.number ? `Choose “${s.asking ? 'Allow' : 'It Matches'}” there to finish.` : 'This takes a few seconds.', '', 'Cancel', ''],
      }[s.link]
      reword('ask-title', title)
      reword('ask-text', warning ? `${body} ${warning}` : body)
      text('no', no)
      text('yes', yes)
      el.yes.hidden = !yes
    }

    text('address-text', s.dials ? 'On the Mac, choose “Show This Mac’s Address” and enter it here.' : 'On the PC, choose “Enter an Address” and type:')
    text('my-address', s.address || 'Not on a network')
    el['my-address'].hidden = s.dials
    el.address.hidden = el['address-actions'].hidden = !s.dials
    el['address-go'].disabled = !el.address.value.trim()
    warn('address-error', s.dials && s.error)

    el.forget.hidden = !s.known
    reword('forget-text', forgetting ? 'Click Again to Forget' : `Forget ${short(s.known || '')}`)
    el.forget.classList.toggle('bad', forgetting)
    text('group', `When ${short(s.known || '') || 'the other computer'} controls ${here}`)
    text('swap-text', mac ? 'Swap Command and Ctrl' : 'Swap Ctrl and Command')
    text('login-text', mac ? 'Open at Login' : 'Start with Windows')
    el.swap.checked = s.swap
    el.login.checked = s.login
    const update = s.update || { step: 'idle' }
    const busy = ['looking', 'getting', 'done'].includes(update.step)
    reword('update-text', {
      looking: 'Looking for Updates', none: 'Up to Date', found: `${update.installs ? 'Update to' : 'Get'} ${update.version}`, getting: 'Updating', done: 'Starting Again',
    }[update.step] || 'Check for Updates')
    text('version', s.version || '')
    el.update.disabled = busy
    el.update.classList.toggle('busy', busy)
    el.update.classList.toggle('good', update.step === 'found')
    warn('update-error', update.step === 'failed' && update.why)
    for (const name of ['pointer', 'scroll']) {
      const near = SPEEDS.reduce((a, b, i) => (Math.abs(b[1] - s[name]) < Math.abs(SPEEDS[a][1] - s[name]) ? i : a), 0)
      el[name].value = near
      el[name].style.setProperty('--at', near / 4)
      // The settings file allows values between the steps.
      text(`${name}-text`, SPEEDS[near][1] === s[name] ? SPEEDS[near][0] : `${s[name]}×`)
    }
    fit()
  }

  /// The window is as tall as what it shows. Asks for where that ends up, not
  /// for where a movement towards it is right now.
  function fit() {
    const now = root.querySelector('.view:not([hidden])')
    if (!now.offsetHeight) return // not on screen
    const tall = TALL[el.stage.dataset.shape]
    root.style.setProperty('--tall', `${tall}px`)
    if (height === tall + now.offsetHeight) return
    height = tall + now.offsetHeight
    root.style.setProperty('--height', `${height}px`)
    send('height', height)
  }

  /// The two halves: whose keyboard is where, and who is there at all.
  function drawStage(showing, live) {
    const s = state
    const found = s.nearby || []
    const strip = { settings: 'Settings', address: 'Connect by Address', nearby: s.link === 'nearby' ? '' : 'Nearby Computers' }[showing] || ''
    const shape = strip ? 'strip' : showing === 'asking' ? 'pair' : showing === 'nearby' ? 'near' : 'home'
    const here = s.os
    const there = (showing === 'nearby' && found[0]?.os) || (here === 'mac' ? 'windows' : 'mac')
    const mine = here === 'mac' ? 'left' : 'right', other = mine === 'left' ? 'right' : 'left'
    const lit = s.controlling && shape === 'home' ? other : mine
    // How much of the picture my half gets.
    const share = { home: s.controlling ? 28 : showing === 'permission' ? 74 : 72, near: 56, pair: 50, strip: 84 }[shape]

    el.stage.dataset.shape = shape
    el.stage.style.setProperty('--to', `${mine === 'left' ? share : 100 - share}%`)
    el.stage.classList.toggle('apart', !live && shape !== 'strip')
    el.strip.hidden = !strip
    if (strip) text('title', strip)

    for (const [side, os] of [[mine, here], [other, there]]) {
      const own = side === mine
      const none = !own && (showing === 'permission' || (shape === 'near' && !found.length))
      el[side].className = `half${side === lit || (shape === 'pair' && s.number && s.link !== 'asking') ? ' lit' : ''}${none ? ' none' : ''}${none && shape === 'near' ? ' seeking' : ''}${!own && shape === 'home' && !live ? ' gone' : ''}`
      el[`${side}-plane`].className = `plane ${os}`
      el[`${side}-word`].className = `word ${os}`
      text(`${side}-word`, none ? '' : os === 'mac' ? 'Mac' : 'PC')
      const switches = shape === 'home' && live && side !== lit
      const connects = shape === 'near' && !own && found.length === 1
      el[side].disabled = !(switches || connects)
      el[side].setAttribute('aria-label', connects ? `Connect to ${short(found[0].name)}` : `${switches ? 'Switch to ' : ''}${own ? (os === 'mac' ? 'this Mac' : 'this PC') : short(s.peer || '') || 'no computer'}${side === lit && shape === 'home' ? ', your keyboard is here' : ''}`)
      text(`number-${side}`, (s.number || '').split(' ')[side === 'left' ? 0 : 1] || '')
      el[`number-${side}`].className = `${os}${!own && s.link === 'asking' ? ' waits' : ''}`
    }
    el.number.hidden = shape !== 'pair' || !s.number

    // The middle of the half that a pointer is in, and a little aside for a guest.
    const middle = side => (side === 'left' ? '(var(--seam) / 2)' : '((100% + var(--seam)) / 2)')
    const put = (id, os, side, more, aside = 0) => {
      el[id].className = `arrow ${more}`
      if (el[id].dataset.os !== os) el[`${id}-pointer`].innerHTML = pointer(el[id].dataset.os = os)
      el[id].style.setProperty('--x', `calc(${middle(side)} + ${aside}px)`)
      el[id].style.top = more === 'guest' ? '54%' : side === lit ? '42%' : '36%'
    }
    const off = showing === 'permission' && here === 'mac'
    put('mine', here, lit, off ? 'off' : '', s.controlled ? (mine === 'left' ? -36 : 34) : 0)
    put('theirs', there, s.controlled ? mine : other, s.controlled ? 'guest' : 'small', s.controlled ? (mine === 'left' ? 24 : -72) : 0)
    // It is not shown next to yours, where it would only be in the way.
    el.theirs.style.opacity = shape !== 'home' || !live || s.controlling ? 0 : 1
    text('theirs-tag', short(s.peer || ''))
  }

  function device({ id, name, os }) {
    const row = document.createElement('div')
    row.className = 'device'
    row.innerHTML = `<span><b></b><small>${os === 'mac' ? 'Mac' : 'Windows'}</small></span><button type="button" class="push primary">Connect</button>`
    row.querySelector('b').textContent = short(name)
    row.querySelector('button').onclick = () => connect(id)
    return row
  }

  const connect = id => { view = 'home'; send('connect', id) }
  el.left.onclick = el.right.onclick = () => (el.stage.dataset.shape === 'near' ? connect(state.nearby[0].id) : send('switch'))
  el.permission.onclick = () => send('permission')
  el.yes.onclick = () => send('allow')
  el.no.onclick = () => send(state.link === 'asking' ? 'cancel' : 'refuse')
  root.querySelectorAll('[data-do=settings]').forEach(b => (b.onclick = () => go('settings')))
  el.back.onclick = () => go(view !== 'address' || state.link === 'nearby' ? 'home' : 'nearby')
  el['by-address'].onclick = () => go('address')
  el.address.oninput = draw
  root.querySelector('.address').onsubmit = e => {
    e.preventDefault()
    if (el.address.value.trim()) send('connect-address', el.address.value.trim())
  }
  el.other.onclick = () => go('nearby')
  el.forget.onclick = () => {
    if (forgetting) { view = 'home'; send('forget') }
    forgetting = !forgetting
    draw()
  }
  el.quit.onclick = () => send('quit')
  el.file.onclick = () => send('settings-file')
  el.log.onclick = () => send('log')
  el.update.onclick = () => send('update')
  el.privacy.onclick = () => send('privacy')
  for (const name of ['swap', 'login']) el[name].onchange = e => send('set', { [name]: e.target.checked })
  for (const name of ['pointer', 'scroll']) el[name].oninput = e => send('set', { [name]: SPEEDS[e.target.value][1] })

  addEventListener('keydown', e => { if (e.key === 'Escape') send('close') })

  document.fonts.ready.then(() => state.os && fit())

  return {
    show: go,
    fit,
    update(next) {
      const before = state.link
      state = { ...next }
      if (isPairing(before) && !isPairing(state.link)) {
        if (!state.error) view = 'home'
        else if (view === 'home') view = 'nearby' // where the reason is shown
      }
      draw()
    },
  }
}

const isPairing = link => ['confirm', 'asked', 'asking'].includes(link)

function hotkeyText(hotkey, mac) {
  const signs = { ctrl: '⌃', control: '⌃', alt: '⌥', option: '⌥', opt: '⌥', shift: '⇧', cmd: '⌘', win: '⌘', gui: '⌘' }
  const words = { cmd: 'Win', gui: 'Win', option: 'Alt', opt: 'Alt', control: 'Ctrl' }
  const name = k => k[0].toUpperCase() + k.slice(1)
  const parts = hotkey.split('+').map(p => p.trim().toLowerCase())
  return mac ? parts.map(p => signs[p] || ` ${name(p)}`).join('') : parts.map(p => words[p] || name(p)).join('+')
}

/// "MacBook-Air.local" is an address; people want the name.
function short(name) {
  return name.replace(/\.local$/, '')
}
