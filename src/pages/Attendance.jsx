import { useEffect, useState } from 'react';
import { useAuth } from '../context/useAuth';
import { Navigate } from 'react-router-dom';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import './Page.css';
import { attendanceApi, profileApi } from '../lib/localBase';

const SUBJECT_OPTIONS = ['Physics', 'Chemistry', 'Maths'];
export default function Attendance() {
    const { user, profile, profileError, loading: authLoading, isTeacher, isStudent } = useAuth();
    const [selectedStudents, setSelectedStudents] = useState({});
    const [selectedField, setSelectedField] = useState('ALL');
    const [teacherSubject, setTeacherSubject] = useState('Physics');
    const [studentSubject, setStudentSubject] = useState('ALL');
    const [message, setMessage] = useState('');
    const queryClient = useQueryClient();

    const studentsQuery = useQuery({
        queryKey: ['students', selectedField],
        enabled: !!user && !!profile && isTeacher,
        queryFn: async () => {
            return await profileApi.listStudents(selectedField);
        },
    });

    const attendanceQuery = useQuery({
        queryKey: ['attendance', user?.id, studentSubject],
        enabled: !!user && !!profile && isStudent,
        queryFn: async () => {
            const data = await attendanceApi.listForStudent(user.id, studentSubject);
            return (data ?? []).map((record) => ({
                ...record,
                status: String(record.status || '').trim().toLowerCase(),
            }));
        },
    });

    const saveAttendanceMutation = useMutation({
        mutationFn: async (records) => {
            await attendanceApi.upsertMany(records);
        },
        onSuccess: () => {
            setMessage(`Attendance saved successfully for ${new Date().toISOString().split('T')[0]} (${teacherSubject})`);
            queryClient.invalidateQueries({ queryKey: ['students'] });
            queryClient.invalidateQueries({ queryKey: ['attendance'] });
        },
        onError: (err) => {
            setMessage('Error saving attendance: ' + (err?.message || 'Unknown error'));
        },
    });

    const students = studentsQuery.data ?? [];
    const attendanceRecords = attendanceQuery.data ?? [];
    const loading = isTeacher ? studentsQuery.isLoading : attendanceQuery.isLoading;
    const saving = saveAttendanceMutation.isPending;

    useEffect(() => {
        if (studentsQuery.error) {
            setTimeout(() => setMessage('Error fetching students: ' + studentsQuery.error.message), 0);
        } else if (attendanceQuery.error) {
            setTimeout(() => setMessage('Error fetching attendance: ' + attendanceQuery.error.message), 0);
        }
    }, [studentsQuery.error, attendanceQuery.error]);

    useEffect(() => {
        if (isTeacher) {
            setTimeout(() => setSelectedStudents({}), 0);
        }
    }, [isTeacher, selectedField, teacherSubject]);

    const handleCheckboxChange = (studentId) => {
        setSelectedStudents(prev => ({
            ...prev,
            [studentId]: !prev[studentId]
        }));
    };

    const saveAttendance = async () => {
        const today = new Date().toISOString().split('T')[0];

        const records = students.map(student => ({
            student_id: student.id,
            date: today,
            subject: teacherSubject,
            status: selectedStudents[student.id] ? 'present' : 'absent',
            marked_by: user.id
        }));

        saveAttendanceMutation.mutate(records);
    };

    if (authLoading || (loading && ((isTeacher && students.length === 0) || (isStudent && attendanceRecords.length === 0)))) return <div className="page-container module-page"><div className="page-content module-content">Loading...</div></div>;
    if (!user) return <Navigate to="/login" />;
    if (profileError) return <div className="page-container module-page"><div className="page-content module-content">{profileError}</div></div>;
    if (!profile) return <div className="page-container module-page"><div className="page-content module-content">Profile not found. Please sign out and log in again.</div></div>;
    if (!isTeacher && !isStudent) return <div className="page-container module-page"><div className="page-content module-content">Unable to load attendance: invalid user role in profile.</div></div>;

    // STUDENT VIEW
    if (isStudent) {
        const totalClasses = attendanceRecords.length;
        const attendedClasses = attendanceRecords.filter(r => String(r.status || '').trim().toLowerCase() === 'present').length;
        const percentage = totalClasses > 0 ? ((attendedClasses / totalClasses) * 100).toFixed(1) : 0;
        const isRefreshing = attendanceQuery.isFetching && !attendanceQuery.isLoading;

        return (
            <div className="page-container module-page">
                <div className="page-content module-content">
                    <div className="module-header">
                        <p className="module-kicker">Attendance</p>
                        <h1>My Attendance</h1>
                    </div>
                    {isRefreshing && (
                        <p className="module-refreshing">
                            Refreshing...
                        </p>
                    )}
                    <div className="form-group module-filter">
                        <label>Subject</label>
                        <select value={studentSubject} onChange={(e) => setStudentSubject(e.target.value)}>
                            <option value="ALL">All Subjects</option>
                            {SUBJECT_OPTIONS.map((subject) => (
                                <option key={subject} value={subject}>{subject}</option>
                            ))}
                        </select>
                    </div>
                    <div className="module-stats-card">
                        <div className={`module-stats-score ${Number(percentage) >= 75 ? 'good' : 'warn'}`}>
                            {percentage}%
                        </div>
                        <p className="module-stats-label">
                            Overall Attendance
                        </p>
                        <div className="module-stats-pairs">
                            <div className="module-stats-pair">
                                <div className="value">{attendedClasses}</div>
                                <div className="label">Present</div>
                            </div>
                            <div className="module-divider" />
                            <div className="module-stats-pair">
                                <div className="value">{totalClasses}</div>
                                <div className="label">Total</div>
                            </div>
                        </div>
                    </div>

                    <div className="module-panel attendance-list-panel">
                        <h2>Recent History</h2>
                        <div className="module-list">
                            {attendanceRecords.slice().reverse().map(record => (
                                <div key={record.id} className="module-list-row">
                                    <span>{record.date}</span>
                                    <span className={String(record.status || '').trim().toLowerCase() === 'present' ? 'status-good' : 'status-warn'}>
                                        {String(record.status || '').toUpperCase()}
                                    </span>
                                </div>
                            ))}
                        </div>
                    </div>
                </div>
            </div>
        );
    }

    // TEACHER VIEW
    return (
        <div className="page-container module-page">
            <div className="page-content module-content">
                <div className="module-header">
                    <p className="module-kicker">Attendance</p>
                    <h1>Mark Attendance</h1>
                </div>
                {studentsQuery.isFetching && !studentsQuery.isLoading && (
                    <p className="module-refreshing">
                        Refreshing...
                    </p>
                )}
                <p className="module-subtext">
                    Field: {selectedField === 'ALL' ? 'All Branches' : selectedField} | Subject: {teacherSubject} | Date: {new Date().toLocaleDateString()}
                </p>
                <div className="form-group module-filter">
                    <label>Filter Branch</label>
                    <select value={selectedField} onChange={(e) => setSelectedField(e.target.value)}>
                        <option value="ALL">All Branches</option>
                        <option value="AIML">BTech AIML</option>
                        <option value="IIOT">BTech IIOT</option>
                        <option value="CSE">BTech CSE</option>
                    </select>
                </div>
                <div className="form-group module-filter">
                    <label>Subject</label>
                    <select value={teacherSubject} onChange={(e) => setTeacherSubject(e.target.value)}>
                        {SUBJECT_OPTIONS.map((subject) => (
                            <option key={subject} value={subject}>{subject}</option>
                        ))}
                    </select>
                </div>

                <div className="module-panel attendance-table">
                    {students.map(student => (
                        <div key={student.id} className="module-list-row attendance-row">
                            <div>
                                <div style={{ fontWeight: 600 }}>{student.email}</div>
                                <div style={{ fontSize: '0.8rem', color: 'var(--color-gray)' }}>ID: {student.id.split('-')[0]}</div>
                            </div>
                            <input
                                type="checkbox"
                                checked={!!selectedStudents[student.id]}
                                onChange={() => handleCheckboxChange(student.id)}
                                style={{ width: '24px', height: '24px', cursor: 'pointer' }}
                            />
                        </div>
                    ))}
                </div>

                {message && <div className={message.includes('Error') ? 'module-message error' : 'module-message success'}>{message}</div>}

                <button
                    onClick={saveAttendance}
                    disabled={saving || students.length === 0}
                    className="auth-submit"
                    style={{ marginTop: '1.2rem', maxWidth: '300px' }}
                >
                    {saving ? 'Saving...' : 'Save Attendance'}
                </button>
            </div>
        </div>
    );
}
