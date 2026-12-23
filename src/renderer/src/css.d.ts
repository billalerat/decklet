import 'react';

declare module 'react' {
  /** Custom properties read by `styles.css`. */
  interface CSSProperties {
    '--u'?: string;
    '--k'?: string;
    '--page'?: number;
    '--columns'?: number;
    '--rows'?: number;
    '--cap'?: string;
    '--shape'?: string;
    '--volume'?: number;
    /** Of a text that must fit. */
    '--letters'?: number;
  }
}
