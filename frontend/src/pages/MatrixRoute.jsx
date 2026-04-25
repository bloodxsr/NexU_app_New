import { MatrixProvider } from '../context/MatrixContext';
import MatrixProtocol from './MatrixProtocol';

export default function MatrixRoute() {
  return (
    <MatrixProvider>
      <MatrixProtocol />
    </MatrixProvider>
  );
}
