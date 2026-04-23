import { Suspense, lazy, useEffect } from 'react';
import Lenis from '@studio-freight/lenis';
import gsap from 'gsap';
import { ScrollTrigger } from 'gsap/ScrollTrigger';
import { BrowserRouter as Router, Routes, Route, useLocation, Navigate } from 'react-router-dom';

import './App.css';
import CardNav from './components/CardNav';
import { AuthProvider } from './context/AuthContext';
import { useAuth } from './context/useAuth';
import { MatrixProvider } from './context/MatrixContext';

import PageTransition from './components/PageTransition';
import ScrollCanvas from './components/ScrollCanvas';
import HomePage from './pages/HomePage';

const NAV_ITEMS = [
  {
    label: 'The Problem',
    bgColor: '#0D0716',
    textColor: '#fff',
    links: [
      { label: 'Why Nexu?', ariaLabel: 'Why Nexu', href: '/problem' },
    ]
  },
  {
    label: 'Features',
    bgColor: '#170D27',
    textColor: '#fff',
    links: [
      { label: 'Core Features', ariaLabel: 'Core Features', href: '/features' },
    ]
  },
  {
    label: 'Tech Stack',
    bgColor: '#271E37',
    textColor: '#fff',
    links: [
      { label: 'Our Stack', ariaLabel: 'Our Tech Stack', href: '/tech' },
    ]
  }
];

const ProblemPage = lazy(() => import('./pages/ProblemPage'));
const FeaturesPage = lazy(() => import('./pages/FeaturesPage'));
const TechPage = lazy(() => import('./pages/TechPage'));
const Auth = lazy(() => import('./pages/Auth'));
const Dashboard = lazy(() => import('./pages/Dashboard'));
const TeacherUpload = lazy(() => import('./pages/TeacherUpload'));
const Attendance = lazy(() => import('./pages/Attendance'));
const Resources = lazy(() => import('./pages/Resources'));
const MatrixProtocol = lazy(() => import('./pages/MatrixProtocol'));
const TeacherAttendance = lazy(() => import('./pages/TeacherAttendance'));
const AdminDashboard = lazy(() => import('./pages/AdminDashboard'));

gsap.registerPlugin(ScrollTrigger);

function App() {
  useEffect(() => {
    const lenis = new Lenis({
      duration: 1.2,
      easing: (t) => Math.min(1, 1.001 - Math.pow(2, -10 * t)),
      direction: 'vertical',
      gestureDirection: 'vertical',
      smooth: true,
      mouseMultiplier: 1,
      smoothTouch: false,
      touchMultiplier: 2,
      infinite: false,
    });

    // Expose Lenis globally for overlay control
    window.lenis = lenis;

    lenis.on('scroll', ScrollTrigger.update);

    const tickerCallback = (time) => {
      lenis.raf(time * 1000);
    };

    gsap.ticker.add(tickerCallback);

    gsap.ticker.lagSmoothing(0);

    return () => {
      lenis.destroy();
      gsap.ticker.remove(tickerCallback);
      window.lenis = undefined;
    };
  }, []);

  return (
    <Router>
      <AuthProvider>
        <AppContent />
      </AuthProvider>
    </Router>
  );
}

function AppContent() {
  const { user, profile } = useAuth();
  const location = useLocation();
  const isInternalPage = ['/dashboard', '/attendance', '/resources', '/teacher/upload', '/matrix', '/teacher-attendance', '/admin'].includes(location.pathname);
  // Force solid black nav everywhere
  const navVariant = 'solid';

  // Re-calculate nav items here to have access to auth context inside AuthProvider
  const currentNavItems = [
    ...(!isInternalPage ? NAV_ITEMS : []),
    ...(user ? [{
      label: 'My Nexu',
      bgColor: '#3D2B56',
      textColor: '#fff',
      links: [
        { label: 'Dashboard', ariaLabel: 'Dashboard', href: '/dashboard' },
        { label: profile?.role === 'teacher' ? 'Mark Attendance' : 'Attendance', ariaLabel: 'Attendance', href: '/attendance' },
        ...(profile?.role === 'teacher' ? [{ label: 'My Attendance', ariaLabel: 'My Attendance', href: '/teacher-attendance' }] : []),
        ...(profile?.role === 'admin' ? [{ label: 'Admin Portal', ariaLabel: 'Admin Portal', href: '/admin' }] : []),
        { label: profile?.role === 'teacher' ? 'Upload' : 'Resources', ariaLabel: 'Resources', href: profile?.role === 'teacher' ? '/teacher/upload' : '/resources' },
        { label: 'Matrix', ariaLabel: 'Matrix Protocol', href: '/matrix' },
      ]
    }] : [])
  ];

  return (
    <PageTransition>
      <div className="app-container">
        <div className="app-content">
          <CardNav
            items={currentNavItems}
            baseColor="#000000"
            menuColor="#ffffff"
            buttonBgColor="#ffffff"
            buttonTextColor="#000000"
            variant={navVariant}
            ease="power3.out"
            isInternalPage={isInternalPage}
          />
          <Suspense
            fallback={
              <div className="loader-container" aria-hidden="true">
                <div className="loader" />
              </div>
            }
          >
            <Routes>
              <Route path="/" element={<HomePage />} />
              <Route path="/problem" element={<ProblemPage />} />
              <Route path="/features" element={<FeaturesPage />} />
              <Route path="/tech" element={<TechPage />} />
              <Route path="/techstack" element={<Navigate to="/tech" replace />} />
              <Route path="/tech-stack" element={<Navigate to="/tech" replace />} />
              <Route path="/login" element={<Auth />} />
              <Route path="/dashboard" element={<Dashboard />} />
              <Route path="/teacher/upload" element={<TeacherUpload />} />
              <Route path="/attendance" element={<Attendance />} />
              <Route path="/teacher-attendance" element={<TeacherAttendance />} />
              <Route path="/resources" element={<Resources />} />
              <Route path="/admin" element={<AdminDashboard />} />
              <Route path="/matrix" element={
                <MatrixProvider>
                  <MatrixProtocol />
                </MatrixProvider>
              } />
            </Routes>
          </Suspense>
        </div>
      </div>
    </PageTransition>
  );
}

export default App;
