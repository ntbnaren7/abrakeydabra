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
//        problem (why waiting will not help), error (why connecting failed),
//        known (name of the paired computer, whatever link says),
//        dials (this computer can connect to an address), address (its own),
//        controlling, controlled, capturing, fresh (just paired, not used yet),
//        hotkey, swap, pointer, scroll, login
// send(action, value): switch, connect id, connect-address text, allow, refuse,
//        cancel, forget, permission, set {name: value}, settings-file, log, quit, close,
//        browse true/false (the list of computers is on screen or not)

const SPEEDS = [['Slowest', 0.5], ['Slower', 0.75], ['Normal', 1], ['Faster', 1.5], ['Fastest', 2]]
const deviceIcon = os => icon(os === 'mac' ? 'laptop' : 'desktop')

function mountPanel(root, send) {
  const item = (id, name, words = '') => `<button type="button" class="item" data-id="${id}">${icon(name)}<span data-id="${id}-text">${words}</span></button>`
  const round = (id, name, words) => `<button type="button" class="round" data-id="${id}" title="${words}" aria-label="${words}">${icon(name)}</button>`
  const push = (id, words = '', more = '') => `<button type="button" class="push ${more}" data-id="${id}">${words}</button>`
  const half = side => `<button type="button" class="half" data-side="${side}" data-id="${side}"><span class="plane" data-id="${side}-plane">${['night', 'day'].map(c => `<i class="${c}">${'<b></b>'.repeat(4)}</i>`).join('')}</span><span class="word" data-id="${side}-word"></span></button>`
  const arrow = id => `<span class="arrow" data-id="${id}" aria-hidden="true"><svg viewBox="0 0 24 24"><path d="M5.500 2.500V19.200L9.600 15.300L12.300 21.400L15.300 20.100L12.600 14.100H18Z"/></svg><em data-id="${id}-tag"></em></span>`
  const speed = (name, words) => `<label class="speed" data-id="${name}-bar"><span>${words}</span><output data-id="${name}-text"></output><input type="range" min="0" max="4" step="1" data-id="${name}" aria-label="${words}"></label>`
  const notice = id => `<p class="notice" data-id="${id}" role="alert">${icon('warning-circle')}<span></span></p>`

  root.classList.add('panel')
  root.innerHTML = `
    <div class="stage" data-id="stage">
      ${half('left')}${half('right')}${arrow('theirs')}${arrow('mine')}
      <output class="number" data-id="number"><span data-id="number-left"></span> <span data-id="number-right"></span></output>
      <header class="strip" data-id="strip"><button type="button" class="back" data-id="back" aria-label="Back">${icon('caret-left')}</button><h2 data-id="title"></h2></header>
    </div>
    <div class="view home">
      <div class="foot"><span><b data-id="status"></b><small data-id="detail"></small></span>${round('open-settings', 'gear-six', 'Settings')}${round('quit', 'power', 'Quit')}</div>
      ${notice('problem')}
    </div>
    <div class="view permission">
      <h2 data-id="permission-title"></h2>
      <p class="hint" data-id="permission-text"></p>
      <ul data-id="permission-list"><li>${icon('cursor-click')}Accessibility</li><li>${icon('keyboard')}Input Monitoring</li></ul>
      <div class="foot">${push('permission', 'Open System Settings', 'primary')}${round('permission-quit', 'power', 'Quit')}</div>
    </div>
    <div class="view nearby">
      <div class="found" data-id="found"></div>
      <p class="searching" data-id="searching">Open Abrakeydabra on your other computer.</p>
      ${notice('error')}
      <div class="foot"><span>${item('by-address', 'network')}</span>${round('nearby-quit', 'power', 'Quit')}</div>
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
      ${speed('pointer', 'Pointer speed')}${speed('scroll', 'Scroll speed')}
      <label class="row"><span data-id="swap-text"></span><input type="checkbox" data-id="swap"></label>
      <label class="row"><span data-id="login-text"></span><input type="checkbox" data-id="login"></label>
      <div class="items">${item('other', 'plus', 'Connect another computer')}${item('forget', 'link-break')}${item('file', 'file-text', 'Open settings file')}${item('log', 'list-magnifying-glass', 'Show log')}</div>
    </div>`

  const el = {}
  root.querySelectorAll('[data-id]').forEach(e => (el[e.dataset.id] = e))
  const text = (id, value) => { if (el[id].textContent !== value) el[id].textContent = value }
  const warn = (id, words) => { el[id].hidden = !words; el[id].querySelector('span').textContent = words || '' }

  let state = {}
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
    for (const e of root.querySelectorAll('.view')) e.hidden = !e.classList.contains(showing)
    if (browsing !== (showing === 'nearby' || showing === 'address')) {
      browsing = !browsing
      send('browse', browsing)
    }

    const keys = hotkeyText(s.hotkey, mac)
    text('status', !live ? peer : s.controlling ? `Controlling ${peer}` : s.controlled ? `Controlled by ${peer}` : peer)
    text('detail', !live ? (s.problem ? 'Can’t connect' : 'Not found on this network') : `${keys} to ${s.controlling ? 'come back' : 'switch'}`)
    warn('problem', s.link === 'waiting' && s.problem)
    drawStage(showing, live)

    text('permission-title', mac ? 'Permission needed' : 'Starting')
    text('permission-text', mac ? 'To share this keyboard and pointer, turn on Abrakeydabra under:' : 'Connecting to the keyboard and mouse.')
    el['permission-list'].hidden = el.permission.parentNode.hidden = !mac

    const found = s.nearby || []
    const key = JSON.stringify(found)
    if (drawnFound !== key) {
      drawnFound = key
      el.found.replaceChildren(...found.map(device))
    }
    el.searching.hidden = found.length > 0
    warn('error', s.error)
    text('by-address-text', s.dials ? 'Enter an address' : 'Show this Mac’s address')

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
        asking: [s.number ? `Waiting for ${peer}` : `Calling ${peer}`, s.number ? 'Choose Allow there to finish.' : 'This takes a few seconds.', '', 'Cancel', ''],
      }[s.link]
      text('ask-title', title)
      text('ask-text', warning ? `${body} ${warning}` : body)
      text('no', no)
      text('yes', yes)
      el.yes.hidden = !yes
    }

    text('address-text', s.dials ? 'On the Mac, choose “Show this Mac’s address” and enter it here.' : 'On the PC, choose “Enter an address” and type:')
    text('my-address', s.address || 'Not on a network')
    el['my-address'].hidden = s.dials
    el.address.hidden = el['address-actions'].hidden = !s.dials
    el['address-go'].disabled = !el.address.value.trim()
    warn('address-error', s.dials && s.error)

    el.forget.hidden = !s.known
    text('forget-text', forgetting ? 'Click again to forget' : `Forget ${short(s.known || '')}`)
    el.forget.classList.toggle('bad', forgetting)
    text('group', `When ${short(s.known || '') || 'the other computer'} controls ${here}`)
    text('swap-text', mac ? 'Swap Command and Ctrl' : 'Swap Ctrl and Command')
    text('login-text', mac ? 'Open at login' : 'Start with Windows')
    el.swap.checked = s.swap
    el.login.checked = s.login
    for (const name of ['pointer', 'scroll']) {
      const near = SPEEDS.reduce((a, b, i) => (Math.abs(b[1] - s[name]) < Math.abs(SPEEDS[a][1] - s[name]) ? i : a), 0)
      el[name].value = near
      el[`${name}-bar`].style.setProperty('--at', (near + 1) / 5)
      el[`${name}-bar`].toggleAttribute('data-full', near === 4)
      // The settings file allows values between the steps.
      text(`${name}-text`, SPEEDS[near][1] === s[name] ? SPEEDS[near][0] : `${s[name]}×`)
    }
  }

  /// The two halves: whose keyboard is where, and who is there at all.
  function drawStage(showing, live) {
    const s = state
    const found = s.nearby || []
    const strip = { settings: 'Settings', address: 'Connect by address', nearby: s.link === 'nearby' ? '' : 'Nearby computers' }[showing] || ''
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
    text('title', strip)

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
      el[id].className = `arrow ${os} ${more}`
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
  el['open-settings'].onclick = () => go('settings')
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
  el.quit.onclick = el['permission-quit'].onclick = el['nearby-quit'].onclick = () => send('quit')
  el.file.onclick = () => send('settings-file')
  el.log.onclick = () => send('log')
  for (const name of ['swap', 'login']) el[name].onchange = e => send('set', { [name]: e.target.checked })
  for (const name of ['pointer', 'scroll']) el[name].oninput = e => send('set', { [name]: SPEEDS[e.target.value][1] })

  addEventListener('keydown', e => { if (e.key === 'Escape') send('close') })

  return {
    show: go,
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
