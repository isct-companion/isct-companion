import {
  ActionIcon,
  Drawer as MantineDrawer,
  Menu,
  Modal as MantineModal,
  Tooltip,
  VisuallyHidden,
  type ActionIconProps,
  type DrawerProps,
  type MenuProps,
  type ModalProps,
} from "@mantine/core";
import { useMergedRef } from "@mantine/hooks";
import { Check, CircleHelp, type LucideIcon } from "lucide-react";
import {
  cloneElement,
  Fragment,
  useEffect,
  useState,
  type ComponentPropsWithRef,
  type CSSProperties,
  type HTMLAttributes,
  type ReactElement,
  type ReactNode,
  type Ref,
} from "react";
import { t } from "../../i18n";
import { useAppModalLayer } from "./modal-state";
import styles from "./overlays.module.scss";

const focusedElement = () =>
  document.activeElement instanceof HTMLElement ? document.activeElement : null;

/** Gives focus back on close to what had it before opening. Mantine's own
 * return looks after the dialog has committed, when a field may already have
 * taken focus, and misses a dialog that is mounted open. */
function useFocusReturn(opened: boolean) {
  const [origin, setOrigin] = useState(() =>
    opened ? focusedElement() : null,
  );
  const [wasOpened, setWasOpened] = useState(opened);
  if (opened !== wasOpened) {
    setWasOpened(opened);
    if (opened) setOrigin(focusedElement());
  }
  useEffect(() => {
    if (!opened) return;
    return () => {
      if (origin?.isConnected) origin.focus({ preventScroll: true });
    };
  }, [opened, origin]);
}

/** What both kinds of dialog need beyond Mantine's: the count that hides
 * native school pages under them, focus given back, and a name even without a
 * title. */
function useDialog<P extends { opened: boolean; title?: ReactNode }>(props: P) {
  useAppModalLayer(props.opened);
  useFocusReturn(props.opened);
  return {
    ...props,
    title: props.title || <VisuallyHidden>{t("ui.confirm")}</VisuallyHidden>,
  };
}

/** A dialog. Mark the field that takes focus on opening `data-autofocus`; the
 * first control does otherwise. */
export const Modal = (props: ModalProps) => (
  <MantineModal {...useDialog(props)} />
);
export const Drawer = (props: DrawerProps) => (
  <MantineDrawer {...useDialog(props)} />
);

/** What an outer trigger (a tooltip, a context menu) hands to the component
 * it wraps, for that component to pass on to its own element. */
type Forwarded = HTMLAttributes<HTMLElement> & { ref?: Ref<HTMLElement> };
/** `child` with an outer trigger's props; what it sets itself wins. */
export function useForwarded(
  child: ReactElement<Forwarded>,
  { ref, ...forwarded }: Forwarded,
) {
  return cloneElement(child, {
    ...forwarded,
    ...child.props,
    style: { ...forwarded.style, ...child.props.style } as CSSProperties,
    ref: useMergedRef(ref, child.props.ref),
  });
}

/** One entry of a menu; `current` draws its checkmark. */
export type MenuAction = {
  label: string;
  current?: boolean;
  /** Shown in the check mark's place. */
  icon?: LucideIcon;
  /** Actions of one section sit together under its name; a line parts
   * sections, named or not. */
  section?: string;
  run: () => void;
};
/** The entries of a menu whose labels line up past a mark or an icon. */
export const MenuActions = ({ actions }: { actions: readonly MenuAction[] }) =>
  actions.map((action, index) => {
    const opens = index === 0 || actions[index - 1].section !== action.section;
    const Icon = action.current ? Check : action.icon;
    return (
      <Fragment key={action.label}>
        {opens && index > 0 && <Menu.Divider />}
        {opens && action.section && <Menu.Label>{action.section}</Menu.Label>}
        <Menu.Item
          leftSection={
            <span className={styles.menuMark}>
              {Icon && <Icon size={14} strokeWidth={1.75} aria-hidden />}
            </span>
          }
          onClick={action.run}
        >
          {action.label}
        </Menu.Item>
      </Fragment>
    );
  });

/** A right-click menu on `children`, at the pointer. Without actions the
 * native menu is left alone. */
export function ContextMenu({
  actions,
  children,
  position = "bottom-start",
  ...forwarded
}: Forwarded & {
  actions: readonly MenuAction[];
  children: ReactElement<Forwarded>;
  position?: MenuProps["position"];
}) {
  const child = useForwarded(children, forwarded);
  return (
    <Menu position={position} offset={0}>
      <Menu.ContextMenu disabled={!actions.length}>{child}</Menu.ContextMenu>
      <Menu.Dropdown>
        <MenuActions actions={actions} />
      </Menu.Dropdown>
    </Menu>
  );
}

/** An icon button, named by the tooltip it shows. */
export const IconButton = ({
  label,
  ...props
}: ActionIconProps &
  Omit<ComponentPropsWithRef<"button">, keyof ActionIconProps> & {
    label: string;
  }) => (
  <Tooltip label={label}>
    <ActionIcon aria-label={label} {...props} />
  </Tooltip>
);

/**
 * A small "?" that explains something on hover or keyboard focus, so the
 * explanation stays out of the way of those who do not need it.
 */
export function InfoTip({
  label,
  children,
}: {
  label: string;
  children: ReactNode;
}) {
  return (
    <Tooltip
      label={children}
      position="top"
      withArrow
      arrowSize={8}
      classNames={{ tooltip: styles.infoTipContent }}
    >
      <ActionIcon
        size="xs"
        radius="xl"
        className={styles.infoTip}
        aria-label={label}
      >
        <CircleHelp size={15} strokeWidth={1.75} aria-hidden />
      </ActionIcon>
    </Tooltip>
  );
}
