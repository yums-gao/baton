import type { JSX } from "preact";

interface IconProps extends JSX.SVGAttributes<SVGSVGElement> {
  size?: number;
}

function Icon({ size = 16, children, ...props }: IconProps) {
  return (
    <svg
      aria-hidden="true"
      fill="none"
      height={size}
      viewBox="0 0 24 24"
      width={size}
      {...props}
    >
      {children}
    </svg>
  );
}

export function BatonMark({ size = 24, ...props }: IconProps) {
  return (
    <Icon size={size} {...props}>
      <path class="baton-stem" d="M5 19 19 5" stroke-linecap="round" stroke-width="3" />
      <path class="baton-cap baton-cap-end" d="m15.8 5.4 2.8 2.8" stroke-linecap="round" stroke-width="5" />
      <path class="baton-cap baton-cap-start" d="m5.4 15.8 2.8 2.8" stroke-linecap="round" stroke-width="5" />
    </Icon>
  );
}

export function SearchIcon(props: IconProps) {
  return (
    <Icon {...props}>
      <circle cx="11" cy="11" r="6.5" stroke="currentColor" stroke-width="1.8" />
      <path d="m16 16 4 4" stroke="currentColor" stroke-linecap="round" stroke-width="1.8" />
    </Icon>
  );
}

export function RefreshIcon(props: IconProps) {
  return (
    <Icon {...props}>
      <path d="M19 8a7.5 7.5 0 1 0 .2 7.5" stroke="currentColor" stroke-linecap="round" stroke-width="1.8" />
      <path d="M19 4v4h-4" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="1.8" />
    </Icon>
  );
}

export function SettingsIcon(props: IconProps) {
  return (
    <Icon {...props}>
      <circle cx="12" cy="12" r="3" stroke="currentColor" stroke-width="1.8" />
      <path d="M19 13.6v-3.2l-2-.5a6 6 0 0 0-.7-1.6l1.1-1.8-2.3-2.3-1.8 1.1a6 6 0 0 0-1.6-.7l-.5-2H8l-.5 2a6 6 0 0 0-1.6.7L4.1 4.2 1.8 6.5l1.1 1.8a6 6 0 0 0-.7 1.6l-2 .5v3.2l2 .5a6 6 0 0 0 .7 1.6l-1.1 1.8 2.3 2.3 1.8-1.1a6 6 0 0 0 1.6.7l.5 2h3.2l.5-2a6 6 0 0 0 1.6-.7l1.8 1.1 2.3-2.3-1.1-1.8a6 6 0 0 0 .7-1.6l2-.5Z" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="1.4" transform="translate(2) scale(.83)" />
    </Icon>
  );
}

export function ArrowIcon(props: IconProps) {
  return (
    <Icon {...props}>
      <path d="M5 12h13M14 7l5 5-5 5" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="1.8" />
    </Icon>
  );
}

export function FolderIcon(props: IconProps) {
  return (
    <Icon {...props}>
      <path d="M3.5 6.5h6l2 2H20.5v9a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2Z" stroke="currentColor" stroke-linejoin="round" stroke-width="1.7" />
    </Icon>
  );
}

export function CheckIcon(props: IconProps) {
  return (
    <Icon {...props}>
      <path d="m5 12.5 4.2 4.2L19 7" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="2" />
    </Icon>
  );
}

export function WarningIcon(props: IconProps) {
  return (
    <Icon {...props}>
      <path d="M12 3.5 21 20H3Z" stroke="currentColor" stroke-linejoin="round" stroke-width="1.7" />
      <path d="M12 9v5M12 17.2v.1" stroke="currentColor" stroke-linecap="round" stroke-width="1.8" />
    </Icon>
  );
}

export function CopyIcon(props: IconProps) {
  return (
    <Icon {...props}>
      <rect height="12" rx="2" stroke="currentColor" stroke-width="1.7" width="11" x="8" y="8" />
      <path d="M16 8V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v9a2 2 0 0 0 2 2h2" stroke="currentColor" stroke-width="1.7" />
    </Icon>
  );
}
