interface Props {
  url: string;
  /** A drawing made of lines, meant to be small. Otherwise a detailed picture. */
  isLine?: boolean;
}

/** The shape of an image, in the colour of the text around it. */
export function InkImage({ url, isLine = true }: Props) {
  return <span className="ink" data-line={isLine} style={{ '--shape': `url("${url}")` }} />;
}
