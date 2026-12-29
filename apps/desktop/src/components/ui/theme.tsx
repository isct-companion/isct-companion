import {
  createTheme,
  defaultVariantColorsResolver,
  type ActionIconProps,
  type ButtonProps,
  type CSSVariablesResolver,
  type EmptyStateProps,
  type MantineColorsTuple,
  type MantineTheme,
} from '@mantine/core'
import clsx from 'clsx'
import { ChevronDown, Eye, EyeOff, Inbox, X } from 'lucide-react'
import type { MouseEvent } from 'react'
import { t } from '@app/i18n'
import styles from './theme.module.scss'

/**
 * Mantine in the app's own look. Every value is one of the design tokens'
 * CSS variables (design/tokens), which switch themselves for light, dark,
 * the background theme and the text size. Mantine is told which scheme is
 * shown (app/use-appearance.ts); its `gray` and `dark` scales, which its own
 * rules for the two reach for, are our neutrals.
 */

/** Mantine wants ten shades a colour; a role has one, and its tints come from
 * `cssVariablesResolver`. */
const role = (value: string) => Array(10).fill(value) as unknown as MantineColorsTuple

const roles = {
  accent: { ink: 'var(--accent)', soft: 'var(--accent-soft)' },
  /** A quiet way out ("Later", an icon): muted text, no tint. */
  muted: { ink: 'var(--muted)', soft: 'var(--surface-3)' },
  /** Plain text that is a control: a menu row, the week shown. */
  ink: { ink: 'var(--ink)', soft: 'var(--surface-3)' },
  ok: { ink: 'var(--ok)', soft: 'var(--ok-soft)' },
  warn: { ink: 'var(--warn)', soft: 'var(--warn-soft)' },
  danger: { ink: 'var(--danger)', soft: 'var(--danger-soft)' },
}
type Role = keyof typeof roles
/** `course` is the colour the element's own `--course` holds. */
export type BadgeColor = Role | 'course'

const type = (name: string) => `calc(var(--type-${name}-size) * var(--text))`

/** The tokens' spacing steps for `gap`, `mt`, `p` … No hyphen in a key: Mantine
 * reads a margin's first one as a minus sign and then finds no such step. */
const spacing = {
  space1: 'var(--space-1)',
  space2: 'var(--space-2)',
  space3: 'var(--space-3)',
  space4: 'var(--space-4)',
  space5: 'var(--space-5)',
  space6: 'var(--space-6)',
  space7: 'var(--space-7)',
  space8: 'var(--space-8)',
  space9: 'var(--space-9)',
  space10: 'var(--space-10)',
  space11: 'var(--space-11)',
  spaceCard: 'var(--space-card)',
  spaceGutter: 'var(--space-gutter)',
  spaceRowGap: 'var(--space-row-gap)',
}

declare module '@mantine/core' {
  export interface MantineThemeColorsOverride {
    colors: Record<BadgeColor | 'gray' | 'dark', MantineColorsTuple>
  }
}

interface RevealGlyphProps {
  reveal: boolean
}

const RevealGlyph = ({ reveal }: RevealGlyphProps) => {
  const Glyph = reveal ? EyeOff : Eye
  return <Glyph size={16} aria-hidden />
}

/** Overlays stand above the page and each other in this order. */
const layers = { modal: 300, popover: 410, tooltip: 420 }

/** Overlays appear at once: a menu or dialog that fades in is late. */
const still = { duration: 0 }

/** Variants of our own, for the tools over a pane: `tool` sits in a
 * `<Group variant="tools">`, `round` stands alone. */
const drawnAs: Record<string, string> = { tool: 'subtle', round: 'light' }
const toolSize: Record<string, string> = {
  tool: '26px',
  round: 'var(--workspace-control-height)',
}

/** A course's colour is known only on its element, so it cannot be one of the
 * root's variables; the design tokens say how much of it a tag takes. */
const courseColors = (variant: string) => {
  const mix = (share: string, base: string) =>
    `color-mix(in srgb, var(--course) var(${share}), var(${base}))`
  const ink = mix('--course-tint-ink', '--ink')
  const grounds: Record<string, string> = {
    filled: 'var(--course)',
    outline: 'transparent',
  }
  const background = grounds[variant] ?? mix('--course-tint-fill', '--surface')
  return {
    background,
    hover: background,
    color: variant === 'filled' ? 'var(--course-on-solid)' : ink,
    border: `1px solid ${variant === 'outline' ? ink : 'transparent'}`,
  }
}

export const theme = createTheme({
  // Mantine's rem sizes assume 16px; the root here is the row size, 14px,
  // times the chosen text size (styles.scss).
  scale: 16 / 14,
  primaryColor: 'accent',
  colors: {
    accent: role(roles.accent.ink),
    muted: role(roles.muted.ink),
    ink: role(roles.ink.ink),
    ok: role(roles.ok.ink),
    warn: role(roles.warn.ink),
    danger: role(roles.danger.ink),
    course: role('var(--course)'),
    gray: [
      'var(--surface-2)',
      'var(--surface-3)',
      'var(--line)',
      'var(--surface-3)',
      'var(--line)',
      'var(--muted)',
      'var(--muted)',
      'var(--muted)',
      'var(--ink)',
      'var(--ink)',
    ],
    /* By what Mantine draws with each: text, quiet text (1–3), lines, what is
       chosen or pressed, a hover or a control's ground, the page, a track. */
    dark: [
      'var(--ink)',
      'var(--muted)',
      'var(--muted)',
      'var(--muted)',
      'var(--line)',
      'var(--surface-3)',
      'var(--surface-2)',
      'var(--surface)',
      'var(--surface-2)',
      'var(--bg)',
    ],
  },
  white: 'var(--surface)',
  black: 'var(--ink)',
  fontFamily: 'var(--font-sans)',
  fontFamilyMonospace: 'ui-monospace, "SF Mono", Menlo, Consolas, monospace',
  fontSizes: {
    xs: type('block'),
    sm: type('note'),
    md: type('row'),
    lg: type('heading'),
    xl: type('title'),
  },
  spacing: {
    ...spacing,
    xs: spacing.space5,
    sm: spacing.space6,
    md: spacing.space8,
    lg: spacing.space9,
    xl: spacing.space11,
  },
  radius: {
    xs: 'var(--radius-chip)',
    sm: 'var(--radius-control)',
    md: 'var(--radius-surface)',
    lg: 'var(--radius-panel)',
    xl: '999px',
  },
  /* A page or document, a pane, a section, a list's part. */
  headings: {
    fontWeight: '600',
    sizes: {
      h1: { fontSize: type('title'), fontWeight: '700', lineHeight: '1.35' },
      h2: { fontSize: type('heading'), lineHeight: '1.35' },
      h3: { fontSize: type('row'), lineHeight: '1.35' },
      h4: { fontSize: type('note'), lineHeight: '1.35' },
      h5: { fontSize: type('note'), lineHeight: '1.35' },
      h6: { fontSize: type('note'), lineHeight: '1.35' },
    },
  },
  lineHeights: { xs: '1.55', sm: '1.55', md: '1.55', lg: '1.55', xl: '1.55' },
  defaultRadius: 'sm',
  shadows: {
    xs: 'var(--shadow)',
    sm: 'var(--shadow)',
    md: 'var(--shadow)',
    lg: 'var(--shadow)',
    xl: 'var(--shadow)',
  },
  variantColorResolver: (input) => {
    if (input.color === 'course') return courseColors(input.variant)
    const colors = defaultVariantColorsResolver({
      ...input,
      variant: drawnAs[input.variant] ?? input.variant,
    })
    return input.variant === 'filled' ? { ...colors, color: 'var(--accent-ink)' } : colors
  },
  components: {
    /* Three kinds (slotledger approach/button-hierarchy): primary is the
       accent fill, at most one per page or dialog ("filled"); secondary is
       the accent tint ("light"); text is accent text only ("subtle"). A
       destructive button takes `color="danger"`. */
    Button: {
      defaultProps: { size: 'xs', loaderProps: { size: 11 } },
      classNames: { root: styles.button },
      vars: (_theme: MantineTheme, { variant }: ButtonProps) => ({
        root:
          variant === 'tool'
            ? {
                '--button-height': toolSize.tool,
                '--button-padding-x': 'var(--space-4)',
                '--button-radius': '999px',
              }
            : {},
      }),
    },
    ActionIcon: {
      defaultProps: { variant: 'subtle', color: 'muted' },
      classNames: { root: styles.actionIcon },
      vars: (_theme: MantineTheme, { variant }: ActionIconProps) => ({
        root:
          variant && variant in toolSize
            ? { '--ai-size': toolSize[variant], '--ai-radius': '999px' }
            : {},
      }),
    },
    CloseButton: {
      defaultProps: { icon: <X size={16} aria-hidden /> },
    },
    Loader: {
      // Whoever shows it says what is loading in words.
      defaultProps: { type: 'oval', size: 11, 'aria-hidden': true },
      classNames: { root: styles.loader },
    },
    // It may hold blocks. This wins over the `span` prop: inside a line of text
    // write `component="span"`.
    Text: { defaultProps: { component: 'div' } },
    Input: {
      defaultProps: { size: 'sm' },
      classNames: { input: styles.input },
    },
    InputWrapper: {
      // A required field says so when it is missing, not with a star.
      defaultProps: { size: 'sm', withAsterisk: false },
    },
    PasswordInput: {
      defaultProps: () => ({
        spellCheck: false,
        'data-trace-sensitive': true,
        visibilityToggleFocusable: true,
        visibilityToggleIcon: RevealGlyph,
        visibilityToggleButtonProps: {
          'aria-label': t('common.showPassword'),
        },
      }),
    },
    // Emptied before each choice, so choosing the same file again counts.
    FileButton: {
      defaultProps: {
        inputProps: {
          onClick: (event: MouseEvent<HTMLInputElement>) => {
            event.currentTarget.value = ''
          },
        },
      },
    },
    Select: {
      defaultProps: {
        allowDeselect: false,
        checkIconPosition: 'right',
        rightSection: <ChevronDown size={14} aria-hidden />,
        maxDropdownHeight: 320,
      },
    },
    MultiSelect: {
      defaultProps: {
        checkIconPosition: 'right',
        rightSection: <ChevronDown size={14} aria-hidden />,
      },
    },
    Combobox: {
      defaultProps: {
        offset: 4,
        zIndex: layers.popover,
        transitionProps: still,
        radius: 'md',
        shadow: 'md',
      },
      classNames: { option: styles.option },
    },
    // A named set of fields, with no box of its own.
    Fieldset: { defaultProps: { variant: 'unstyled' } },
    // The mark on the accent fill, dark where the accent is light.
    Checkbox: { defaultProps: { iconColor: 'var(--accent-ink)' } },
    Radio: { defaultProps: { iconColor: 'var(--accent-ink)' } },
    Switch: { defaultProps: { withThumbIndicator: false } },
    SegmentedControl: { defaultProps: { withItemsBorders: false } },
    Chip: { defaultProps: { size: 'xs', variant: 'light' } },
    Popover: {
      defaultProps: {
        offset: 4,
        zIndex: layers.popover,
        transitionProps: still,
        radius: 'lg',
        shadow: 'md',
      },
      classNames: { dropdown: styles.popover },
    },
    Menu: {
      defaultProps: {
        offset: 4,
        zIndex: layers.popover,
        transitionProps: still,
        radius: 'md',
        shadow: 'md',
      },
    },
    Tooltip: {
      defaultProps: {
        position: 'bottom',
        offset: 6,
        openDelay: 500,
        zIndex: layers.tooltip,
        transitionProps: still,
        events: { hover: true, focus: true, touch: false },
      },
      classNames: { tooltip: styles.tooltip },
      // The page's colours the other way round, in both schemes.
      vars: () => ({
        tooltip: {
          '--tooltip-bg': 'var(--ink)',
          '--tooltip-color': 'var(--surface)',
        },
      }),
    },
    Modal: {
      defaultProps: () => ({
        closeButtonProps: { 'aria-label': t('common.close') },
        zIndex: layers.modal,
        transitionProps: still,
        radius: 'lg',
        keepMountedMode: 'display-none',
        // `useFocusReturn` in overlays.tsx says why.
        returnFocus: false,
      }),
      classNames: { inner: styles.dialogInner },
    },
    Drawer: {
      defaultProps: () => ({
        closeButtonProps: { 'aria-label': t('common.close') },
        zIndex: layers.modal,
        transitionProps: still,
        radius: 0,
        returnFocus: false,
      }),
      classNames: {
        inner: styles.dialogInner,
        content: styles.drawer,
        body: styles.drawerBody,
      },
    },
    /* The one tag (slotledger approach/chip-variants): a soft tint, an outline
       (a quiz) or filled (an exam, in its course's colour). */
    Badge: {
      defaultProps: {
        component: 'span',
        variant: 'light',
        color: 'muted',
        size: 'md',
        radius: 'xs',
        tt: 'none',
        fw: 600,
      },
      classNames: { root: styles.badge },
    },
    /* The one empty state (slotledger approach/loading-skeleton): a muted
       icon, one short line and at most one action. `sm` sits inside a list or
       a narrow pane. */
    EmptyState: {
      defaultProps: { icon: <Inbox /> },
      classNames: (_theme: MantineTheme, { size }: EmptyStateProps) => ({
        root: clsx(styles.empty, size === 'sm' && styles.emptySmall),
        indicator: styles.emptyIcon,
      }),
    },
    Pill: { defaultProps: { radius: 'xs' } },
    Card: {
      defaultProps: { radius: 'md', withBorder: true },
      classNames: { root: styles.card },
    },
    /* A row of a list that opens something: a title, one muted line under it,
       what marks it before and a tag after. */
    NavLink: {
      defaultProps: { color: 'ink', variant: 'light', noWrap: true },
      classNames: {
        root: styles.navLink,
        label: styles.navLinkLabel,
        section: styles.navLinkSection,
      },
    },
    Progress: { defaultProps: { radius: 'xl' } },
    Collapse: {
      defaultProps: {
        keepMounted: false,
        keepMountedMode: 'display-none',
        transitionDuration: 0,
      },
    },
    Paper: { defaultProps: { radius: 'md' } },
    Group: {
      defaultProps: { gap: 'space7' },
      classNames: { root: styles.group },
    },
    Stack: {
      defaultProps: { gap: 'space7' },
      classNames: { root: styles.stack },
    },
    Alert: {
      defaultProps: { variant: 'light' },
      classNames: { root: styles.alert, icon: styles.alertIcon },
    },
    // Narrow enough to stay in the gap beside a list's rows.
    ScrollArea: {
      defaultProps: { scrollbarSize: 8 },
      classNames: { thumb: styles.scrollThumb },
    },
    // Inside a sentence, in that sentence's own type.
    Anchor: { defaultProps: { inherit: true } },
    Table: { defaultProps: { fz: 'sm', verticalSpacing: 'space3' } },
    DataList: { defaultProps: { gap: 'space3' } },
    Accordion: {
      defaultProps: {
        keepMounted: false,
        transitionDuration: 0,
        chevronPosition: 'left',
      },
    },
  },
})

/* Written under each scheme: Mantine writes its own shades of every colour
   there, over anything in `variables`. The tokens they hold follow the scheme
   themselves, so both get the same. */
const schemeVariables = {
  ...Object.fromEntries(
    Object.entries(roles).flatMap(([name, { ink, soft }]) =>
      Object.entries({
        text: ink,
        filled: ink,
        'filled-hover': `color-mix(in srgb, ${ink} 88%, var(--ink))`,
        light: soft,
        'light-hover': `color-mix(in srgb, ${ink} 10%, ${soft})`,
        'light-color': ink,
        outline: ink,
        'outline-hover': soft,
      }).map(([shade, value]) => [`--mantine-color-${name}-${shade}`, value])
    )
  ),
  '--mantine-color-text': 'var(--ink)',
  '--mantine-color-body': 'var(--surface)',
  '--mantine-color-error': 'var(--danger)',
  '--mantine-color-success': 'var(--ok)',
  '--mantine-color-placeholder': 'var(--muted)',
  '--mantine-color-dimmed': 'var(--muted)',
  '--mantine-color-anchor': 'var(--accent)',
  '--mantine-color-disabled': 'var(--surface-3)',
  '--mantine-color-disabled-color': 'color-mix(in srgb, var(--muted) 55%, transparent)',
  '--mantine-color-disabled-border': 'var(--line)',
}
export const cssVariablesResolver: CSSVariablesResolver = () => ({
  variables: {},
  light: schemeVariables,
  // White is a ground in light and the brightest text in dark.
  dark: { ...schemeVariables, '--mantine-color-white': 'var(--ink)' },
})
