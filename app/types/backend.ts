// What the commands in src-tauri/src/commands.rs take and return, and the events the app sends.

export type AuthKind = 'none' | 'basic' | 'token' | 'issued';

export type ConnectionProblem =
  'unreachable' | 'certificate' | 'unauthorized' | 'forbidden' | 'rateLimited' | 'serverError' | 'notNtfy' | 'storage';

export type ConnectionState =
  | { state: 'idle' }
  /** There are topics, and the server lets none of them be read. */
  | { state: 'topicsRefused' }
  | { state: 'connecting' }
  | { state: 'connected' }
  | { state: 'disconnected'; since: number; problem: ConnectionProblem; detail: string };

export interface Server {
  id: number;
  url: string;
  auth: AuthKind;
  username: string | null;
  /** When the access token the app had issued runs out, in Unix seconds. */
  tokenExpiresAt: number | null;
  lastSeenAt: number | null;
  retention: number | null;
  createdAt: number;
  /** Whether what is exchanged with the server is encrypted. */
  encrypted: boolean;
  connection: ConnectionState;
}

export interface Subscription {
  id: number;
  serverId: number;
  topic: string;
  displayName: string | null;
  backfilled: boolean;
  /** Why the topic is left out of the connection: the server refuses to let the account read it. */
  problem: 'forbidden' | null;
  createdAt: number;
}

export interface Counts {
  unread: number;
  starred: number;
  /** Only the subscriptions that have unread messages. */
  subscriptions: { subscriptionId: number; unread: number }[];
}

export interface Sources {
  servers: Server[];
  subscriptions: Subscription[];
  counts: Counts;
}

export interface Tag {
  name: string;
  /** The emoji the tag stands for, if it names one. */
  emoji?: string;
}

export interface Attachment {
  name: string;
  url: string;
  /** The MIME type, when the server could tell. */
  type?: string;
  /** In bytes. */
  size?: number;
  /** When the server deletes the file, in Unix seconds. */
  expires?: number;
}

export type MessageAction = { id: string; label: string; clear: boolean } & (
  | { action: 'view'; url: string }
  | { action: 'http'; url: string; method: string; headers?: Record<string, string>; body?: string }
  | { action: 'copy'; value: string }
);

export interface Message {
  /** The app's own number for the message; it stays when the publisher updates the message. */
  id: number;
  serverId: number;
  subscriptionId: number;
  topic: string;
  ntfyId: string;
  sequenceId: string;
  /** When it was published, in Unix seconds. */
  time: number;
  receivedAt: number;
  title: string | null;
  body: string;
  markdown: boolean;
  /** 1 (lowest) to 5 (urgent); 3 is the default. */
  priority: number;
  tags: Tag[];
  click: string | null;
  icon: string | null;
  actions: MessageAction[];
  attachment: Attachment | null;
  read: boolean;
  starred: boolean;
}

/** Which messages to list. Every condition that is set must hold. */
export interface MessageFilter {
  serverId?: number;
  subscriptionId?: number;
  unread?: boolean;
  starred?: boolean;
  text?: string;
  minPriority?: number;
  /** Published at or after this moment, in Unix seconds. */
  from?: number;
  until?: number;
}

export type AttachmentState = 'downloaded' | 'downloading' | 'remote' | 'expired';

export interface Settings {
  /** How many days messages are kept; null keeps them for good. */
  retentionDays: number | null;
  externalImages: boolean;
  /** Whether a notification says so when a server has been out of reach for a while. */
  disconnectNotice: boolean;
}

/** What the app says about itself as its window opens. */
export interface Startup {
  /** Whether to walk the user through setting the app up. */
  firstRun: boolean;
}

/** A stretch of time in which messages from a server may have been missed, in Unix seconds. */
export interface Gap {
  id: number;
  serverId: number;
  fromTime: number;
  toTime: number;
}

/** One published version of the app (src-tauri/src/releases.rs). */
export interface Release {
  /** Its tag without the `v`. */
  version: string;
  /** What the release is called. */
  title: string;
  /** What the release says about itself, in Markdown. */
  notes: string;
  /** When it was published, as GitHub writes it (ISO 8601). */
  publishedAt: string | null;
}

/** The published versions, newest first. */
export interface ReleaseHistory {
  releases: Release[];
  /** When GitHub last answered, in Unix seconds. */
  fetchedAt: number | null;
  /** Why GitHub could not be read just now, in the program's own words. */
  failure: string | null;
}

/** What the app knows about a newer version of itself. */
export interface UpdateStatus {
  /** Whether this copy updates itself. A development build does not. */
  supported: boolean;
  /** The version that is running. */
  current: string;
  /** The newer version, once one was found. */
  available: string | null;
  phase: 'idle' | 'checking' | 'downloading' | 'installing';
  /** When the app last looked and got an answer, in Unix seconds. */
  checkedAt: number | null;
  /** How much of the update has been downloaded, in bytes, and how much there is if known. */
  downloaded: number;
  total: number | null;
  /** Why the last look or the last installation failed, in the program's own words. */
  failure: string | null;
  /** Which of the two failed, while `failure` is set. */
  failedStep: 'check' | 'install' | null;
}

/** Whether the app starts when the user logs in, and whether this copy can be set to. */
export interface Autostart {
  enabled: boolean;
  available: boolean;
}

export type SignIn =
  | { method: 'anonymous' }
  | { method: 'password'; username: string; password: string; keepPassword: boolean }
  | { method: 'token'; token: string };

export type BackendEvent =
  | ({ type: 'connection'; serverId: number } & ConnectionState)
  | { type: 'message'; message: Message; updated: boolean; notify: boolean }
  | { type: 'messageCleared'; message: Message }
  | { type: 'messageDeleted'; messageId: number; subscriptionId: number }
  | { type: 'subscriptionsChanged'; serverId: number }
  | { type: 'messagesMissed'; gap: Gap }
  | { type: 'update'; status: UpdateStatus }
  | { type: 'resync' }
  | { type: 'attachment'; messageId: number }
  | { type: 'messagesRemoved'; messageIds: number[] }
  | { type: 'openRequested' };

/** What a press on a notification, or on the menu of the app's icon, asks the window to show. */
export type OpenRequest =
  | { kind: 'message'; messageId: number }
  | { kind: 'subscription'; subscriptionId: number }
  | { kind: 'settings' }
  | { kind: 'update' };

/**
 * Whether the system shows the app's notifications. `notAsked`: macOS has not asked the user yet.
 * `unavailable`: this copy cannot show any, which is what a development build is.
 */
export type NotificationPermission = 'allowed' | 'denied' | 'notAsked' | 'unavailable';

/** How a command fails: `kind` picks the text to show, `detail` is the failure in the app's own words. */
export interface BackendError {
  kind: string;
  detail: string;
}
