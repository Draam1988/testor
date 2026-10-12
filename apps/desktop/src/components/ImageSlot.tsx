import { useRef } from "react";
import type { Asset } from "@testor/shared";
import { assetSrc } from "../model";
import { Icon } from "./Icon";

interface Props {
  asset: Asset | undefined;
  onPick: (file: File) => void;
  onRemove: () => void;
  /** Компактный вид — для вариантов ответа. */
  compact?: boolean;
}

/** Картинка вопроса или варианта: превью с кнопкой удаления либо кнопка «добавить». */
export function ImageSlot({ asset, onPick, onRemove, compact }: Props) {
  const input = useRef<HTMLInputElement>(null);

  const picker = (
    <input
      ref={input}
      type="file"
      accept="image/*"
      hidden
      onChange={(e) => {
        const file = e.target.files?.[0];
        if (file) onPick(file);
        e.target.value = "";
      }}
    />
  );

  if (!asset) {
    return (
      <>
        {picker}
        <button
          type="button"
          className={compact ? "btn btn-icon" : "btn btn-secondary image-add"}
          title="Добавить картинку (можно вставить из буфера: Cmd/Ctrl+V)"
          onClick={() => input.current?.click()}
        >
          <Icon name="image" />
          {!compact && " Добавить картинку"}
        </button>
      </>
    );
  }

  return (
    <div className={compact ? "image-slot compact" : "image-slot"}>
      {picker}
      <img src={assetSrc(asset)} alt="" onClick={() => input.current?.click()} title="Заменить картинку" />
      <button type="button" className="image-remove" title="Убрать картинку" onClick={onRemove}>
        <Icon name="x" size={13} />
      </button>
    </div>
  );
}
