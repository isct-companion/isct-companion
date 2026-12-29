import {
  ContextMenu as ContextMenuPrimitive,
  Dialog,
  DropdownMenu,
  Popover as PopoverPrimitive,
} from "radix-ui";
import { Check, ChevronRight, type LucideIcon } from "lucide-react";
import {
  createContext,
  useContext,
  useState,
  type CSSProperties,
  type HTMLAttributes,
  type ComponentProps,
  type ReactNode,
  Fragment,
} from "react";
import { usePageLayer, useTopPageLayer } from "./page-layer";
import { useAppModalLayer } from "./modal-state";
import { t } from "../../i18n";
import { cx, spacing, type Size } from "./layout";
import { CloseButton } from "./controls";
import { createPortal } from "react-dom";

const focusedElement = () =>
  document.activeElement instanceof HTMLElement ? document.activeElement : null;

type ModalProps = {
  opened: boolean;
  onClose: () => void;
  title?: ReactNode;
  children: ReactNode;
  size?: string;
  centered?: boolean;
  /** Filled in by the person: a click outside or Escape must not lose it, so
   * only its own buttons close it. */
  holdsInput?: boolean;
  closeOnClickOutside?: boolean;
  closeOnEscape?: boolean;
  withCloseButton?: boolean;
  keepMounted?: boolean;
  classNames?: { body?: string };
  styles?: { body?: CSSProperties };
  overlayProps?: { backgroundOpacity?: number; blur?: number };
};
function DialogSurface({
  opened,
  onClose,
  title,
  children,
  size = "md",
  centered,
  holdsInput = false,
  closeOnClickOutside = !holdsInput,
  closeOnEscape = !holdsInput,
  withCloseButton = true,
  keepMounted,
  classNames,
  styles,
  overlayProps,
  drawer,
}: ModalProps & { drawer?: boolean }) {
  // A modal covers the whole window, so it never mounts in a pane's nested
  // layer, whose ancestors may confine and clip it.
  const layer = useTopPageLayer();
  useAppModalLayer(opened);
  // Where focus returns on close, read while rendering the open state: a field
  // with autoFocus takes focus as the dialog commits, before Radix's focus
  // scope looks, and Radix then skips onOpenAutoFocus.
  const [returnFocus, setReturnFocus] = useState(() =>
    opened ? focusedElement() : null,
  );
  const [wasOpened, setWasOpened] = useState(opened);
  if (opened !== wasOpened) {
    setWasOpened(opened);
    if (opened) setReturnFocus(focusedElement());
  }
  // A camera must keep its video/canvas refs while the dialog releases modality.
  // Radix changes its content implementation when modal changes; a stable portal
  // keeps the preview mounted while its host is moved to the new dialog body.
  const [retainedBody] = useState(() =>
    keepMounted ? document.createElement("div") : null,
  );
  const [attachBody] = useState(() => (host: HTMLDivElement | null) => {
    if (host && retainedBody) host.append(retainedBody);
  });
  const width =
    typeof size === "number"
      ? size
      : ((
          { xs: 320, sm: 380, md: 440, lg: 620, xl: 780 } as Record<
            string,
            number
          >
        )[size] ?? size);
  return (
    <>
      {retainedBody && createPortal(children, retainedBody)}
      <Dialog.Root
        open={opened}
        onOpenChange={(open) => {
          if (!open) onClose();
        }}
        modal={opened}
      >
        <Dialog.Portal container={layer} forceMount={keepMounted || undefined}>
          {opened && (
            <Dialog.Overlay
              className="uiDialogOverlay"
              style={{
                backgroundColor: `rgba(0,0,0,${overlayProps?.backgroundOpacity ?? 0.6})`,
                backdropFilter: overlayProps?.blur
                  ? `blur(${overlayProps.blur}px)`
                  : undefined,
              }}
            />
          )}
          <Dialog.Content
            forceMount={keepMounted || undefined}
            className={cx(
              "uiDialogContent",
              drawer && "uiDrawerContent",
              centered && "uiDialogCentered",
            )}
            style={{ width, display: !opened ? "none" : undefined }}
            aria-describedby={undefined}
            onEscapeKeyDown={(event) => {
              if (!closeOnEscape) event.preventDefault();
            }}
            onInteractOutside={(event) => {
              if (!closeOnClickOutside) event.preventDefault();
            }}
            onOpenAutoFocus={(event) => {
              if (!opened) event.preventDefault();
            }}
            onCloseAutoFocus={(event) => {
              // These controlled dialogs have no Radix Trigger to restore focus to.
              event.preventDefault();
              if (returnFocus?.isConnected)
                returnFocus.focus({ preventScroll: true });
            }}
          >
            <header className="uiDialogHeader">
              <Dialog.Title
                className={cx("uiDialogTitle", !title && "uiVisuallyHidden")}
              >
                {title ?? t("ui.confirm")}
              </Dialog.Title>
              {withCloseButton && (
                <Dialog.Close asChild>
                  <CloseButton aria-label={t("common.close")} />
                </Dialog.Close>
              )}
            </header>
            <div
              className={cx("uiDialogBody", classNames?.body)}
              style={styles?.body}
            >
              {retainedBody ? <div ref={attachBody} /> : children}
            </div>
          </Dialog.Content>
        </Dialog.Portal>
      </Dialog.Root>
    </>
  );
}
export const Modal = (props: ModalProps) => <DialogSurface {...props} />;
export const Drawer = ({
  position,
  ...props
}: ModalProps & { position?: "right" }) => <DialogSurface {...props} drawer />;

type Placement =
  | "top"
  | "bottom"
  | "left"
  | "right"
  | "top-start"
  | "top-end"
  | "bottom-start"
  | "bottom-end";
const placement = (value: Placement) => ({
  side: value.split("-")[0] as "top" | "bottom" | "left" | "right",
  align: (value.endsWith("-end")
    ? "end"
    : value.endsWith("-start")
      ? "start"
      : "center") as "start" | "center" | "end",
});
const Floating = createContext<{
  position: Placement;
  offset: number;
  width?: number;
  withArrow?: boolean;
  closeOnClickOutside?: boolean;
  onDismiss?: () => void;
  updatePositionStrategy?: "optimized" | "always";
  focusOnOpen?: boolean;
}>({ position: "bottom", offset: 4 });
type FloatingProps = {
  children: ReactNode;
  opened?: boolean;
  onChange?: (open: boolean) => void;
  position?: Placement;
  offset?: number;
  width?: number;
  withinPortal?: boolean;
  withArrow?: boolean;
  arrowSize?: number;
  shadow?: string;
  trapFocus?: boolean;
  /** For a dropdown with controls of its own: opening moves focus onto it,
   * so Tab continues inside instead of skipping the portalled content. */
  focusOnOpen?: boolean;
  closeOnClickOutside?: boolean;
  onDismiss?: () => void;
  /** "always" follows the anchor every frame, for an anchor that a transform
   * animation may still be moving. */
  updatePositionStrategy?: "optimized" | "always";
};
function PopoverRoot({
  children,
  opened,
  onChange,
  position = "bottom",
  offset = 4,
  width,
  withArrow,
  closeOnClickOutside,
  onDismiss,
  trapFocus,
  focusOnOpen,
  updatePositionStrategy,
}: FloatingProps) {
  return (
    <Floating.Provider
      value={{
        position,
        offset,
        width,
        withArrow,
        closeOnClickOutside,
        onDismiss,
        updatePositionStrategy,
        focusOnOpen,
      }}
    >
      <PopoverPrimitive.Root
        open={opened}
        onOpenChange={
          onChange ??
          ((open) => {
            if (!open) onDismiss?.();
          })
        }
        modal={trapFocus}
      >
        {children}
      </PopoverPrimitive.Root>
    </Floating.Provider>
  );
}
function PopoverContent({
  p,
  className,
  ...props
}: HTMLAttributes<HTMLDivElement> & { p?: Size }) {
  const layer = usePageLayer();
  const config = useContext(Floating);
  return (
    <PopoverPrimitive.Portal container={layer}>
      <PopoverPrimitive.Content
        {...props}
        {...placement(config.position)}
        sideOffset={config.offset}
        updatePositionStrategy={config.updatePositionStrategy}
        className={cx("uiPopover", className)}
        style={{ width: config.width, padding: spacing(p), ...props.style }}
        onOpenAutoFocus={(event) => {
          // Focus the dropdown itself, not its first control, so nothing is
          // pressed by accident and Tab starts at the top.
          event.preventDefault();
          if (config.focusOnOpen && event.currentTarget instanceof HTMLElement)
            event.currentTarget.focus({ preventScroll: true });
        }}
        onEscapeKeyDown={() => config.onDismiss?.()}
        onInteractOutside={(event) => {
          if (config.closeOnClickOutside === false) event.preventDefault();
        }}
      >
        {props.children}
        {config.withArrow && (
          <PopoverPrimitive.Arrow
            className="uiPopoverArrow"
            width={10}
            height={5}
          />
        )}
      </PopoverPrimitive.Content>
    </PopoverPrimitive.Portal>
  );
}
export const Popover = Object.assign(PopoverRoot, {
  Target: ({ children }: { children: ReactNode }) => (
    <PopoverPrimitive.Trigger asChild>{children}</PopoverPrimitive.Trigger>
  ),
  /** Places the dropdown by this element without making it a toggle. Props
   * and ref an outer `asChild` hands it pass on to that element. */
  Anchor: (props: ComponentProps<typeof PopoverPrimitive.Anchor>) => (
    <PopoverPrimitive.Anchor asChild {...props} />
  ),
  Dropdown: PopoverContent,
});
function MenuRoot({
  children,
  opened,
  onChange,
  position = "bottom",
  offset = 4,
  width,
}: FloatingProps) {
  return (
    <Floating.Provider value={{ position, offset, width }}>
      <DropdownMenu.Root open={opened} onOpenChange={onChange}>
        {children}
      </DropdownMenu.Root>
    </Floating.Provider>
  );
}
/** An entry that opens a further menu beside it. */
function MenuSub({
  label,
  leftSection,
  children,
}: {
  label: ReactNode;
  leftSection?: ReactNode;
  children: ReactNode;
}) {
  const layer = usePageLayer();
  return (
    <DropdownMenu.Sub>
      <DropdownMenu.SubTrigger className="uiMenuItem uiMenuSub">
        {leftSection && <span>{leftSection}</span>}
        {label}
        <ChevronRight size={14} strokeWidth={1.75} aria-hidden />
      </DropdownMenu.SubTrigger>
      <DropdownMenu.Portal container={layer}>
        <DropdownMenu.SubContent
          className="uiMenu"
          sideOffset={4}
          collisionPadding={8}
        >
          {children}
        </DropdownMenu.SubContent>
      </DropdownMenu.Portal>
    </DropdownMenu.Sub>
  );
}
function MenuContent({ className, ...props }: HTMLAttributes<HTMLDivElement>) {
  const layer = usePageLayer();
  const config = useContext(Floating);
  return (
    <DropdownMenu.Portal container={layer}>
      <DropdownMenu.Content
        {...props}
        {...placement(config.position)}
        sideOffset={config.offset}
        className={cx("uiMenu", className)}
        style={{ minWidth: config.width, ...props.style }}
      />
    </DropdownMenu.Portal>
  );
}
export const Menu = Object.assign(MenuRoot, {
  Target: ({ children }: { children: ReactNode }) => (
    <DropdownMenu.Trigger asChild>{children}</DropdownMenu.Trigger>
  ),
  Dropdown: MenuContent,
  Sub: MenuSub,
  Label: ({
    className,
    ...props
  }: ComponentProps<typeof DropdownMenu.Label>) => (
    <DropdownMenu.Label {...props} className={cx("uiMenuLabel", className)} />
  ),
  Item: ({
    leftSection,
    onClick,
    ...props
  }: Omit<React.ComponentProps<typeof DropdownMenu.Item>, "onClick"> & {
    leftSection?: ReactNode;
    onClick?: () => void;
  }) => (
    <DropdownMenu.Item
      {...props}
      className={cx("uiMenuItem", props.className)}
      onSelect={onClick}
    >
      {leftSection && <span>{leftSection}</span>}
      {props.children}
    </DropdownMenu.Item>
  ),
});

/** One entry of a right-click menu; `current` draws its checkmark. */
export type ContextAction = {
  label: string;
  current?: boolean;
  /** Shown in the check mark's place. */
  icon?: LucideIcon;
  /** Actions of one section sit together under its name; a line parts
   * sections, named or not. */
  section?: string;
  run: () => void;
};
/**
 * A right-click menu on `children`. Radix anchors it to the pointer itself
 * rather than to an element, so no ancestor's transform, containment or
 * animation can move it. Without actions the native menu is left alone.
 */
export function ContextMenu({
  actions,
  children,
}: {
  actions: readonly ContextAction[];
  children: ReactNode;
}) {
  const layer = usePageLayer();
  return (
    <ContextMenuPrimitive.Root>
      <ContextMenuPrimitive.Trigger asChild disabled={!actions.length}>
        {children}
      </ContextMenuPrimitive.Trigger>
      <ContextMenuPrimitive.Portal container={layer}>
        <ContextMenuPrimitive.Content className="uiMenu">
          {actions.map((action, index) => {
            const opens =
              index === 0 || actions[index - 1].section !== action.section;
            const Icon = action.current ? Check : action.icon;
            return (
              <Fragment key={action.label}>
                {opens && index > 0 && (
                  <ContextMenuPrimitive.Separator className="uiMenuSeparator" />
                )}
                {opens && action.section && (
                  <ContextMenuPrimitive.Label className="uiMenuLabel">
                    {action.section}
                  </ContextMenuPrimitive.Label>
                )}
                <ContextMenuPrimitive.Item
                  className="uiMenuItem"
                  onSelect={action.run}
                >
                  <span>
                    {Icon ? (
                      <Icon size={14} strokeWidth={1.75} aria-hidden />
                    ) : (
                      <span className="uiMenuGap" />
                    )}
                  </span>
                  {action.label}
                </ContextMenuPrimitive.Item>
              </Fragment>
            );
          })}
        </ContextMenuPrimitive.Content>
      </ContextMenuPrimitive.Portal>
    </ContextMenuPrimitive.Root>
  );
}
