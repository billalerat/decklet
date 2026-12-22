import 'react';

declare module 'react' {
  /** Custom properties read by `styles.css`. */
  interface CSSProperties {
    '--page'?: number;
  }
}
