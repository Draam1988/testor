import type { DetailedHTMLProps, HTMLAttributes } from "react";

// Элемент <math-field> из MathLive для JSX.
declare module "react" {
  namespace JSX {
    interface IntrinsicElements {
      "math-field": DetailedHTMLProps<HTMLAttributes<HTMLElement>, HTMLElement>;
    }
  }
}
