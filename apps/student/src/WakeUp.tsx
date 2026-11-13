import { useEffect, useState } from "preact/hooks";
import { Icon } from "./Icon";

/** Показ «НЕ СПИ!» после звонка учителя: оверлей висит 2,5 секунды и исчезает сам. */
export function WakeUp() {
  const [visible, setVisible] = useState(true);

  useEffect(() => {
    navigator.vibrate?.([200, 100, 200]);
    const timer = setTimeout(() => setVisible(false), 2500);
    return () => clearTimeout(timer);
  }, []);

  if (!visible) return null;
  return (
    <div class="wake-up" role="alert">
      <div class="wake-up-bell">
        <Icon name="bell" size={72} stroke={1.4} />
      </div>
      <h1>НЕ СПИ!</h1>
      <p class="wake-up-hint">Учитель напоминает — вернитесь к работе</p>
    </div>
  );
}
