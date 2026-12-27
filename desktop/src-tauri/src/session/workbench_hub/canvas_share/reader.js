(() => {
  'use strict';
  const get = id => document.getElementById(id);
  const nodes = Array.from(document.querySelectorAll('main li'));
  const branches = Array.from(document.querySelectorAll('main > ul > li'));
  const groups = Array.from(document.querySelectorAll('details'));
  const index = nodes.map(node => {
    const own = node.firstElementChild.tagName === 'DETAILS' ? node.firstElementChild : node;
    const text = Array.from(own.children).filter(c => c.tagName !== 'UL').map(c => c.textContent).join(' ');
    return [node, text.toLocaleLowerCase()];
  });
  let step = -1;
  let zoom = 100;
  function draw() {
    const term = get('search').value.trim().toLocaleLowerCase();
    const presenting = step >= 0;
    get('play').textContent = presenting ? '结束演示' : '逐支演示';
    get('play').setAttribute('aria-pressed', String(presenting));
    get('prev').hidden = get('next').hidden = !presenting;
    get('prev').disabled = step <= 0;
    get('next').disabled = step >= branches.length - 1;
    nodes.forEach(node => { node.hidden = !!term; node.classList.remove('hit'); });
    let count = 0;
    if (term) {
      for (const [node, text] of index) {
        if (!text.includes(term)) continue;
        count++;
        node.classList.add('hit');
        for (let p = node; p; p = p.parentElement) {
          if (p.tagName === 'LI') p.hidden = false;
          if (p.tagName === 'DETAILS') p.open = true;
        }
        if (node.firstElementChild.tagName === 'DETAILS') node.firstElementChild.open = true;
      }
    }
    if (presenting) {
      branches.forEach((node, i) => { node.hidden = i !== step; });
      groups.forEach(group => { group.open = true; });
    }
    get('status').textContent = presenting ? (step+1)+' / '+branches.length+' 支' :
      term ? (count ? '匹配 '+count+' 项' : '没有匹配项') : nodes.length+' 项';
  }
  function present(next) {
    step = Math.max(-1, Math.min(branches.length - 1, next));
    get('search').value = '';
    draw();
    window.scrollTo(0, 0);
  }
  function scale(value) {
    zoom = Math.min(250, Math.max(50, value));
    document.querySelector('main').style.fontSize = zoom+'%';
    get('zoom').textContent = zoom+'%';
  }
  get('minus').onclick = () => scale(zoom-10);
  get('plus').onclick = () => scale(zoom+10);
  get('zoom').onclick = () => scale(100);
  get('expand').onclick = () => groups.forEach(g => { g.open = true; });
  get('collapse').onclick = () => groups.forEach(g => { g.open = false; });
  get('play').onclick = () => present(step < 0 ? 0 : -1);
  get('prev').onclick = () => present(step-1);
  get('next').onclick = () => present(step+1);
  get('search').oninput = () => { step = -1; draw(); };
  document.addEventListener('keydown', event => {
    if (step < 0 || event.target === get('search') || event.altKey || event.metaKey || event.ctrlKey) return;
    if (event.key === 'Escape') present(-1);
    if (event.key === 'ArrowRight' && step+1 < branches.length) present(step+1);
    if (event.key === 'ArrowLeft' && step > 0) present(step-1);
  });
  document.querySelectorAll('[data-jump]').forEach(button => {
    button.onclick = () => {
      const target = get(button.dataset.jump);
      if (!target) return;
      present(-1);
      for (let p = target.parentElement; p; p = p.parentElement) {
        if (p.tagName === 'DETAILS') p.open = true;
      }
      target.classList.add('hit');
      target.scrollIntoView({block:'center'});
    };
  });
  draw();
})();
