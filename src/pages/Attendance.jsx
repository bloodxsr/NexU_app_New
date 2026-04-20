import { useEffect, useState } from 'react';
import { useAuth } from '../context/useAuth';
import { Navigate } from 'react-router-dom';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import './Page.css';
import { attendanceApi, profileApi } from '../lib/localBase';

const SUBJECT_OPTIONS = ['Physics', 'Chemistry', 'Maths'];
const SEMESTER_OPTIONS = ['1', '2', '3', '4', '5', '6', '7', '8'];
const SECTION_OPTIONS = ['A', 'B', 'C'];

const toIsoDate = (value) => {
    const raw = String(value || '').trim();
    if (!raw) return '';
    return raw.length >= 10 ? raw.slice(0, 10) : raw;
};

const isWithinRange = (date, fromDate, toDate) => {
    if (!date) return false;
    if (fromDate && date < fromDate) return false;
    if (toDate && date > toDate) return false;
    return true;
};

export default function Attendance() {
    const { user, profile, profileError, loading: authLoading, isTeacher, isStudent } = useAuth();
    const [selectedStudents, setSelectedStudents] = useState({});
    const [selectedField, setSelectedField] = useState('ALL');
    const [selectedSemester, setSelectedSemester] = useState('ALL');
    const [selectedSection, setSelectedSection] = useState('ALL');
    const [teacherSubject, setTeacherSubject] = useState('Physics');
    const [studentSubject, setStudentSubject] = useState('ALL');
    const [message, setMessage] = useState('');
    const [exportFromDate, setExportFromDate] = useState('');
    const [exportToDate, setExportToDate] = useState('');
    const [exportMessage, setExportMessage] = useState({ text: '', type: '' });
    const [isExporting, setIsExporting] = useState(false);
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
    const filteredStudents = students.filter((student) => {
        const studentField = String(student.field_of_study || '');
        const studentSemester = String(student.semester || '');
        const studentSection = String(student.section || '').toUpperCase();

        const fieldMatches = selectedField === 'ALL' || studentField === selectedField;
        const semesterMatches = selectedSemester === 'ALL' || studentSemester === selectedSemester;
        const sectionMatches = selectedSection === 'ALL' || studentSection === selectedSection;

        return fieldMatches && semesterMatches && sectionMatches;
    });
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
    }, [isTeacher, selectedField, selectedSemester, selectedSection, teacherSubject]);

    const handleCheckboxChange = (studentId) => {
        setSelectedStudents(prev => ({
            ...prev,
            [studentId]: !prev[studentId]
        }));
    };

    const saveAttendance = async () => {
        const today = new Date().toISOString().split('T')[0];

        const records = filteredStudents.map(student => ({
            student_id: student.id,
            date: today,
            subject: teacherSubject,
            status: selectedStudents[student.id] ? 'present' : 'absent',
            marked_by: user.id
        }));

        if (records.length === 0) {
            setMessage('Error saving attendance: No students found for the selected section filters');
            return;
        }

        saveAttendanceMutation.mutate(records);
    };

    const buildExportRows = async () => {
        const exportResults = await Promise.allSettled(
            filteredStudents.map(async (student) => {
                const rawRecords = await attendanceApi.listForStudent(student.id, teacherSubject);
                const normalized = (rawRecords ?? [])
                    .map((record) => ({
                        date: toIsoDate(record.date),
                        status: String(record.status || '').trim().toLowerCase(),
                    }))
                    .filter((record) => isWithinRange(record.date, exportFromDate, exportToDate));

                const presentCount = normalized.filter((record) => record.status === 'present').length;
                const totalCount = normalized.length;
                const absentCount = Math.max(totalCount - presentCount, 0);
                const attendancePct = totalCount > 0 ? Number(((presentCount / totalCount) * 100).toFixed(1)) : 0;

                return {
                    studentName: student.username || student.email || 'Unknown',
                    studentEmail: student.email || '-',
                    studentId: student.id,
                    field: student.field_of_study || '-',
                    semester: student.semester || '-',
                    section: String(student.section || '-').toUpperCase(),
                    subject: teacherSubject,
                    presentCount,
                    absentCount,
                    totalCount,
                    attendancePct,
                };
            })
        );

        const rows = exportResults
            .filter((result) => result.status === 'fulfilled')
            .map((result) => result.value)
            .sort((a, b) => a.studentName.localeCompare(b.studentName));

        const failedCount = exportResults.length - rows.length;
        return { rows, failedCount };
    };

    const handleExportSectionExcel = async () => {
        if (filteredStudents.length === 0) {
            setExportMessage({ text: 'No students found for the selected section filters.', type: 'error' });
            return;
        }
        if (exportFromDate && exportToDate && exportFromDate > exportToDate) {
            setExportMessage({ text: 'From date cannot be after To date.', type: 'error' });
            return;
        }

        setIsExporting(true);
        setExportMessage({ text: 'Preparing Excel export...', type: 'success' });
        try {
            const { rows, failedCount } = await buildExportRows();
            const XLSX = await import('xlsx');

            const worksheet = XLSX.utils.json_to_sheet(
                rows.map((row, index) => ({
                    '#': index + 1,
                    Student: row.studentName,
                    Email: row.studentEmail,
                    'Student ID': row.studentId,
                    Branch: row.field,
                    Semester: row.semester,
                    Section: row.section,
                    Subject: row.subject,
                    Present: row.presentCount,
                    Absent: row.absentCount,
                    Total: row.totalCount,
                    'Attendance %': row.attendancePct,
                    'From Date': exportFromDate || 'Start',
                    'To Date': exportToDate || 'Latest',
                }))
            );

            worksheet['!cols'] = [
                { wch: 5 },
                { wch: 18 },
                { wch: 26 },
                { wch: 15 },
                { wch: 10 },
                { wch: 10 },
                { wch: 10 },
                { wch: 12 },
                { wch: 10 },
                { wch: 10 },
                { wch: 8 },
                { wch: 12 },
                { wch: 12 },
                { wch: 12 },
            ];

            const workbook = XLSX.utils.book_new();
            XLSX.utils.book_append_sheet(workbook, worksheet, 'Section Attendance');

            const stamp = new Date().toISOString().split('T')[0];
            const fieldSlug = selectedField === 'ALL' ? 'all-branches' : selectedField.toLowerCase();
            const semSlug = selectedSemester === 'ALL' ? 'all-semesters' : `sem-${selectedSemester}`;
            const secSlug = selectedSection === 'ALL' ? 'all-sections' : `sec-${selectedSection.toLowerCase()}`;
            const filename = `attendance-${fieldSlug}-${semSlug}-${secSlug}-${teacherSubject.toLowerCase()}-${stamp}.xlsx`;

            XLSX.writeFile(workbook, filename);
            if (failedCount > 0) {
                setExportMessage({ text: `Excel exported with partial data: ${filename} (${failedCount} students failed to load).`, type: 'error' });
            } else {
                setExportMessage({ text: `Excel exported: ${filename}`, type: 'success' });
            }
        } catch (error) {
            setExportMessage({ text: `Excel export failed: ${error?.message || 'Unknown error'}`, type: 'error' });
        } finally {
            setIsExporting(false);
        }
    };

    const handleExportSectionPdf = async () => {
        if (filteredStudents.length === 0) {
            setExportMessage({ text: 'No students found for the selected section filters.', type: 'error' });
            return;
        }
        if (exportFromDate && exportToDate && exportFromDate > exportToDate) {
            setExportMessage({ text: 'From date cannot be after To date.', type: 'error' });
            return;
        }

        setIsExporting(true);
        setExportMessage({ text: 'Preparing PDF export...', type: 'success' });
        try {
            const { rows, failedCount } = await buildExportRows();
            const [{ default: jsPDF }, { default: autoTable }] = await Promise.all([
                import('jspdf'),
                import('jspdf-autotable'),
            ]);

            const doc = new jsPDF({ orientation: 'landscape', unit: 'pt', format: 'a4' });
            const stamp = new Date().toISOString().split('T')[0];
            const fieldLabel = selectedField === 'ALL' ? 'All Branches' : selectedField;
            const semLabel = selectedSemester === 'ALL' ? 'All Semesters' : `Semester ${selectedSemester}`;
            const secLabel = selectedSection === 'ALL' ? 'All Sections' : `Section ${selectedSection}`;
            const rangeLabel = `${exportFromDate || 'Start'} to ${exportToDate || 'Latest'}`;

            doc.setFontSize(15);
            doc.text('Section Attendance Report', 40, 40);
            doc.setFontSize(10);
            doc.text(`Branch: ${fieldLabel} | ${semLabel} | ${secLabel}`, 40, 60);
            doc.text(`Subject: ${teacherSubject} | Date Range: ${rangeLabel}`, 40, 74);
            doc.text(`Generated: ${new Date().toLocaleString()}`, 40, 88);

            autoTable(doc, {
                startY: 104,
                head: [['#', 'Student', 'Email', 'Branch', 'Section', 'Present', 'Absent', 'Total', 'Attendance %']],
                body: rows.map((row, index) => [
                    index + 1,
                    row.studentName,
                    row.studentEmail,
                    row.field,
                    row.section,
                    row.presentCount,
                    row.absentCount,
                    row.totalCount,
                    `${row.attendancePct}%`,
                ]),
                theme: 'grid',
                styles: { fontSize: 9, cellPadding: 4 },
                headStyles: { fillColor: [18, 18, 18], textColor: [255, 255, 255] },
                alternateRowStyles: { fillColor: [245, 245, 245] },
            });

            const fieldSlug = selectedField === 'ALL' ? 'all-branches' : selectedField.toLowerCase();
            const semSlug = selectedSemester === 'ALL' ? 'all-semesters' : `sem-${selectedSemester}`;
            const secSlug = selectedSection === 'ALL' ? 'all-sections' : `sec-${selectedSection.toLowerCase()}`;
            const filename = `attendance-${fieldSlug}-${semSlug}-${secSlug}-${teacherSubject.toLowerCase()}-${stamp}.pdf`;
            doc.save(filename);

            if (failedCount > 0) {
                setExportMessage({ text: `PDF exported with partial data: ${filename} (${failedCount} students failed to load).`, type: 'error' });
            } else {
                setExportMessage({ text: `PDF exported: ${filename}`, type: 'success' });
            }
        } catch (error) {
            setExportMessage({ text: `PDF export failed: ${error?.message || 'Unknown error'}`, type: 'error' });
        } finally {
            setIsExporting(false);
        }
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
                    Field: {selectedField === 'ALL' ? 'All Branches' : selectedField} | Semester: {selectedSemester === 'ALL' ? 'All' : selectedSemester} | Section: {selectedSection === 'ALL' ? 'All' : selectedSection} | Subject: {teacherSubject} | Date: {new Date().toLocaleDateString()}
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
                    <label>Filter Semester</label>
                    <select value={selectedSemester} onChange={(e) => setSelectedSemester(e.target.value)}>
                        <option value="ALL">All Semesters</option>
                        {SEMESTER_OPTIONS.map((semester) => (
                            <option key={semester} value={semester}>Semester {semester}</option>
                        ))}
                    </select>
                </div>
                <div className="form-group module-filter">
                    <label>Filter Section</label>
                    <select value={selectedSection} onChange={(e) => setSelectedSection(e.target.value)}>
                        <option value="ALL">All Sections</option>
                        {SECTION_OPTIONS.map((section) => (
                            <option key={section} value={section}>Section {section}</option>
                        ))}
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
                    {filteredStudents.length === 0 && (
                        <div className="module-list-row" style={{ justifyContent: 'center', color: 'var(--color-gray)' }}>
                            No students found for this branch/semester/section selection.
                        </div>
                    )}
                    {filteredStudents.map(student => (
                        <div key={student.id} className="module-list-row attendance-row">
                            <div>
                                <div style={{ fontWeight: 600 }}>{student.email}</div>
                                <div style={{ fontSize: '0.8rem', color: 'var(--color-gray)' }}>Sem {student.semester || '-'} | Sec {student.section || '-'} | ID: {student.id.split('-')[0]}</div>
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

                <div className="module-panel attendance-list-panel" style={{ marginTop: '1.2rem' }}>
                    <h2>Export Attendance By Section</h2>
                    <p className="module-subtext" style={{ marginBottom: '1rem' }}>
                        Export filtered attendance for {selectedSection === 'ALL' ? 'all sections' : `Section ${selectedSection}`} with optional date range.
                    </p>
                    <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(180px, 1fr))', gap: '0.8rem', marginBottom: '1rem' }}>
                        <div className="form-group" style={{ marginBottom: 0 }}>
                            <label>From Date</label>
                            <input
                                type="date"
                                value={exportFromDate}
                                onChange={(e) => setExportFromDate(e.target.value)}
                            />
                        </div>
                        <div className="form-group" style={{ marginBottom: 0 }}>
                            <label>To Date</label>
                            <input
                                type="date"
                                value={exportToDate}
                                onChange={(e) => setExportToDate(e.target.value)}
                            />
                        </div>
                    </div>
                    {exportMessage.text && (
                        <div className={exportMessage.type === 'error' ? 'module-message error' : 'module-message success'} style={{ marginBottom: '1rem' }}>
                            {exportMessage.text}
                        </div>
                    )}
                    <div style={{ display: 'flex', gap: '0.6rem', flexWrap: 'wrap' }}>
                        <button
                            type="button"
                            className="module-btn"
                            onClick={handleExportSectionExcel}
                            disabled={isExporting || filteredStudents.length === 0}
                        >
                            {isExporting ? 'Preparing...' : 'Export Excel'}
                        </button>
                        <button
                            type="button"
                            className="module-btn ghost"
                            onClick={handleExportSectionPdf}
                            disabled={isExporting || filteredStudents.length === 0}
                        >
                            {isExporting ? 'Preparing...' : 'Export PDF'}
                        </button>
                    </div>
                </div>

                {message && <div className={message.includes('Error') ? 'module-message error' : 'module-message success'}>{message}</div>}

                <button
                    onClick={saveAttendance}
                    disabled={saving || filteredStudents.length === 0}
                    className="auth-submit"
                    style={{ marginTop: '1.2rem', maxWidth: '300px' }}
                >
                    {saving ? 'Saving...' : 'Save Attendance'}
                </button>
            </div>
        </div>
    );
}
