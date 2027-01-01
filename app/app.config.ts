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
    // The label's blue is @shuo/ui's, which is too dark to read on the dark background: there it
    // takes the lighter step that the rest of the dark interface uses for the primary color.
    formField: {
      defaultVariants: { size: 'lg' },
      slots: {
        label: 'block font-medium text-(--ui-color-primary-700) dark:text-(--ui-color-primary-300) truncate'
      }
    },
    // The dashboard components assume the whole viewport and fold away below `lg`. Here they sit
    // under the title bar, in a window that is never narrow enough to fold (its minimum width is
    // set in src-tauri/tauri.conf.json).
    dashboardGroup: { base: 'absolute' },
    dashboardSidebar: { slots: { root: 'flex min-h-0 bg-(--sidebar)' } },
    dashboardPanel: { slots: { root: 'min-h-0' } }
  }
});
