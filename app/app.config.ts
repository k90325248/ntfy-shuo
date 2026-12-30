export default defineAppConfig({
  ui: {
    // `brand` is defined in assets/css/main.css.
    colors: { primary: 'brand', neutral: 'slate' },
    button: { defaultVariants: { size: 'md' } },
    input: { defaultVariants: { size: 'lg' } },
    inputNumber: { defaultVariants: { size: 'lg' } },
    select: { defaultVariants: { size: 'lg' } },
    selectMenu: { defaultVariants: { size: 'lg' } },
    textarea: { defaultVariants: { size: 'lg' } },
    formField: { defaultVariants: { size: 'lg' } },
    // The dashboard components assume the whole viewport and fold away below `lg`. Here they sit
    // under the title bar, in a window that is never narrow enough to fold (its minimum width is
    // set in src-tauri/tauri.conf.json).
    dashboardGroup: { base: 'absolute' },
    dashboardSidebar: { slots: { root: 'flex min-h-0 bg-(--sidebar)' } },
    dashboardPanel: { slots: { root: 'min-h-0' } }
  }
});
