// 菜单栏

export interface MenuEntry {
  key: string;
  label: string;
  shortcut?: string;
  action?: () => void;
  /** 勾选态（面板显隐等） */
  checked?: boolean;
}

export interface MenuDef {
  id: string;
  label: string;
  entries: (MenuEntry | "sep")[];
}

export class MenuBar {
  private openMenu: HTMLElement | null = null;

  constructor(private root: HTMLElement, private menus: MenuDef[]) {
    this.build();
  }

  private build(): void {
    this.root.innerHTML = "";
    this.root.className = "menubar";
    const badge = document.createElement("span");
    badge.className = "logo-badge";
    badge.textContent = "M";
    this.root.appendChild(badge);
    const appTitle = document.createElement("span");
    appTitle.className = "menubar-appname";
    appTitle.textContent = "MENGAYING";
    this.root.appendChild(appTitle);

    for (const menu of this.menus) {
      const btn = document.createElement("button");
      btn.className = "menubar-title";
      btn.textContent = menu.label;
      btn.addEventListener("click", (e) => {
        e.stopPropagation();
        this.toggle(menu, btn);
      });
      btn.addEventListener("mouseenter", () => {
        if (this.openMenu) this.toggle(menu, btn);
      });
      this.root.appendChild(btn);
    }

    document.addEventListener("click", () => this.close());
    document.addEventListener("keydown", (e) => {
      if (e.key === "Escape") this.close();
    });
  }

  private toggle(menu: MenuDef, anchor: HTMLElement): void {
    const wasOpen = this.openMenu !== null;
    this.close();
    if (wasOpen) return;
    const pop = document.createElement("div");
    pop.className = "menu-pop";
    for (const entry of menu.entries) {
      if (entry === "sep") {
        const sep = document.createElement("div");
        sep.className = "menu-sep";
        pop.appendChild(sep);
        continue;
      }
      const item = document.createElement("button");
      item.className = "menu-item";
      const lab = document.createElement("span");
      if (entry.checked !== undefined) {
        const ck = document.createElement("span");
        ck.className = "menu-check";
        ck.textContent = entry.checked ? "✓" : "";
        item.appendChild(ck);
      }
      lab.textContent = entry.label;
      item.appendChild(lab);
      if (entry.shortcut) {
        const k = document.createElement("span");
        k.className = "menu-shortcut";
        k.textContent = entry.shortcut;
        item.appendChild(k);
      }
      item.addEventListener("click", () => {
        this.close();
        entry.action?.();
      });
      pop.appendChild(item);
    }
    const rect = anchor.getBoundingClientRect();
    pop.style.left = rect.left + "px";
    pop.style.top = rect.bottom + 2 + "px";
    document.body.appendChild(pop);
    this.openMenu = pop;
  }

  private close(): void {
    this.openMenu?.remove();
    this.openMenu = null;
  }
}
