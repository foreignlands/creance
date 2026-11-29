import { createRoot } from 'react-dom/client';
import { StatusBar } from './StatusBar';

const el = document.getElementById('root');
if (el) {
  createRoot(el).render(<StatusBar />);
}
